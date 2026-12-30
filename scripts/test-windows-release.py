"""Exercise the actual release checks offline, with disposable files and a mock GitHub CLI."""
import hashlib
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import textwrap
import unittest
from unittest.mock import patch


WORKFLOWS = Path(__file__).resolve().parent.parent / ".github" / "workflows"
PIPELINE = (WORKFLOWS / "windows-build.yml").read_text(encoding="utf-8")


def job(name):
    start = PIPELINE.index(f"\n  {name}:\n") + 1
    return re.split(r"^  \w+:$", PIPELINE[start + 2:], maxsplit=1, flags=re.MULTILINE)[0]


def run_checks(name):
    code = job(name).split("        run: |\n", 1)[1]
    exec(compile(textwrap.dedent(code), f"windows-build.yml/{name}", "exec"), {})


class Permissions(unittest.TestCase):
    def test_pinned_actions_and_read_only_builds(self):
        for path in WORKFLOWS.glob("*.yml"):
            yaml = path.read_text(encoding="utf-8")
            for action in re.findall(r"uses: (\S+)", yaml):
                self.assertRegex(action, r"^[\w./-]+@[0-9a-f]{40}$", path.name)
            self.assertEqual(yaml.count("actions/checkout@"), yaml.count("persist-credentials: false"))
            self.assertIn("contents: read", yaml)
            self.assertEqual(yaml.count("contents: write"), int(path.name == "windows-build.yml"))
        self.assertIn("contents: write", job("publish"))
        self.assertNotIn("checkout@", job("publish"))
        self.assertNotIn("id-token:", job("build"))
        self.assertNotIn("--clobber", PIPELINE)
        self.assertIn("format('refs/tags/{0}', inputs.release) || inputs.ref", job("source"))
        self.assertIn("ref: $" + "{{ needs.source.outputs.revision }}", job("build"))

    def test_signatures_precede_hashing_and_publication(self):
        package = job("package")
        self.assertEqual(package.count("azure/artifact-signing-action@"), 2)
        sequence = ["if (!$env:PUBLISHER", "azure/login@", "Sign the native app",
                    "Get-FileHash $compiler", "Compress-Archive", "ISCC.exe",
                    "Sign the installer", "Expand-Archive", "Get-AuthenticodeSignature",
                    "TimeStamperCertificate", "SignerCertificate.Subject", "Hash final packages",
                    "actions/upload-artifact@"]
        offsets = [package.index(t) for t in sequence]
        self.assertEqual(offsets, sorted(offsets))
        self.assertIn("needs: [source, package]", job("publish"))
        self.assertIn("if: inputs.release != ''", job("publish"))
        self.assertNotIn("choco install", PIPELINE)


@unittest.skipIf(sys.version_info < (3, 11), "Ubuntu release jobs use Python 3.11+")
class ReleaseChecks(unittest.TestCase):
    def setUp(self):
        root = tempfile.TemporaryDirectory()
        self.addCleanup(root.cleanup)
        self.addCleanup(os.chdir, Path.cwd())
        os.chdir(root.name)
        settings = patch.dict(os.environ, dict(
            TAG="v4.0.5", GITHUB_OUTPUT="output", GITHUB_REPOSITORY="test/fixture",
            GITHUB_SHA="a" * 40, REVISION="a" * 40, ARCH="both", GITHUB_REF="refs/heads/main",
        ))
        settings.start()
        self.addCleanup(settings.stop)
        Path("Cargo.toml").write_text('[package]\nversion = "4.0.5"\n', encoding="utf-8")

    def test_tag_source_and_version_must_agree(self):
        with patch.object(subprocess, "check_output", return_value="a" * 40):
            run_checks("source")
            self.assertIn("version=4.0.5", Path("output").read_text())
            for bad in ("v4.0.4", "v4.0.5\nextra", "main", "v4.0.5-rc1"):
                with patch.dict(os.environ, TAG=bad), self.assertRaises(ValueError):
                    run_checks("source")
        with patch.object(subprocess, "check_output", side_effect=["a" * 40, "b" * 40]):
            with self.assertRaises(ValueError):
                run_checks("source")
        with patch.dict(os.environ, TAG=""), patch.object(subprocess, "check_output", return_value="b"*40):
            run_checks("source")

    def test_tag_moves_and_incomplete_or_changed_packages_stop_upload(self):
        packages = Path("packages")
        packages.mkdir()
        names = ["Setup.exe", "Setup-arm64.exe", "windows-x64.zip", "windows-arm64.zip"]
        with patch.object(subprocess, "run") as upload, patch.object(subprocess, "check_output") as resolve:
            resolve.return_value = "a" * 40
            with self.assertRaises(FileNotFoundError):
                run_checks("publish")
            for suffix in names:
                payload = packages / ("Ashina-4.0.5-" + suffix)
                payload.write_bytes(b"test")
                digest = hashlib.sha256(payload.read_bytes()).hexdigest()
                Path(str(payload) + ".sha256").write_text(f"{digest}  {payload.name}", encoding="ascii")
            (packages / "unrelated.exe").write_bytes(b"other")
            resolve.return_value = "b" * 40
            with self.assertRaises(ValueError):
                run_checks("publish")
            resolve.return_value = "a" * 40
            payload.write_bytes(b"changed")
            with self.assertRaises(ValueError):
                run_checks("publish")
            upload.assert_not_called()
            payload.write_bytes(b"test")
            run_checks("publish")
            upload.assert_called_once()
            args = upload.call_args[0][0]
            self.assertEqual(args[:4], ["gh", "release", "upload", "v4.0.5"])
            self.assertEqual(len(args[4:-2]), 8)
            self.assertFalse(any("unrelated" in a for a in args))
            self.assertTrue(upload.call_args[1]["check"])

    def test_release_must_belong_to_main_even_when_main_has_advanced(self):
        tag = "b"*40
        with patch.object(subprocess, "check_output", side_effect=[tag, tag, tag]) as gh:
            run_checks("source")
            self.assertIn(f"revision={tag}", Path("output").read_text())
            self.assertIn(f"repos/test/fixture/compare/{tag}...{'a'*40}", gh.call_args.args[0])
        with patch.object(subprocess, "check_output", side_effect=[tag, tag, "c"*40]):
            with self.assertRaisesRegex(ValueError, "not on main"):
                run_checks("source")
        with patch.dict(os.environ, GITHUB_REF="refs/heads/experimental"), \
                patch.object(subprocess, "check_output", return_value=tag):
            with self.assertRaisesRegex(ValueError, "Run from main"):
                run_checks("source")


if __name__ == "__main__":
    unittest.main()
