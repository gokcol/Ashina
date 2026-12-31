#!/usr/bin/env python3
"""Generate GitHub and Microsoft Store notes from the bundled changelog."""
import argparse
import json
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def read_changelog():
    # The bundled JSON is UTF-8 even when Windows defaults to a legacy code page.
    return json.loads((ROOT / "changelog.json").read_text(encoding="utf-8"))


def render(changelog, version):
    if not re.fullmatch(r"\d+\.\d+\.\d+", version):
        raise ValueError("Use a release version such as 2.4.3")
    notes = next((r for r in changelog["releases"] if r["version"] == version), None)
    if notes is None or not notes["changes"]:
        raise ValueError(f"No release notes for {version}; move completed unreleased changes into a release entry first")
    changes = notes["changes"]
    if not all(isinstance(c, str) and c.strip() for c in changes):
        raise ValueError("Release changes must be nonempty strings")
    number = tuple(map(int, version.split(".")))
    brand = "Ashina" if number >= (3, 1, 3) else "SkyPDF" if number >= (3, 1, 2) else "MyPDF"
    github = f"## {brand} {version}\n\n" + "\n".join(f"- {c}" for c in changes) + "\n"
    store = f"{brand} {version}\n\n" + "\n".join(f"• {c}" for c in changes) + "\n"
    if len(store) > 1500:
        raise ValueError("Microsoft Store notes exceed 1,500 characters; shorten the shared release entry")
    return github, store


def sync_readme(markdown, changelog):
    """Only the source notes track main. Download links always track published assets."""
    start, end = "<!-- desktop-notes:start -->", "<!-- desktop-notes:end -->"
    if markdown.count(start) != 1 or markdown.count(end) != 1 or markdown.index(start) > markdown.index(end):
        raise ValueError("Expected one desktop-notes section in README.md")
    latest = changelog["releases"][0]
    github, _ = render(changelog, latest["version"])
    return markdown.split(start)[0] + start + "\n#" + github + end + markdown.split(end)[1]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--sync-readme", action="store_true", help="Refresh the desktop changelog in README.md")
    parser.add_argument("--version")
    parser.add_argument("--out-dir", type=Path)
    args = parser.parse_args()
    if args.sync_readme:
        if args.version or args.out_dir:
            parser.error("--sync-readme always uses the first desktop release entry")
        path = ROOT / "README.md"
        path.write_text(sync_readme(path.read_text(encoding="utf-8"), read_changelog()), encoding="utf-8")
        return
    if not args.version or not args.out_dir:
        parser.error("supply --version and --out-dir, or --sync-readme")
    github, store = render(read_changelog(), args.version)
    args.out_dir.mkdir(parents=True, exist_ok=True)
    (args.out_dir / "github-release.md").write_text(github, encoding="utf-8")
    (args.out_dir / "release-notes.txt").write_text(store, encoding="utf-8")


if __name__ == "__main__":
    main()
