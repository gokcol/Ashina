import importlib.util
import re
import unittest
from pathlib import Path

spec = importlib.util.spec_from_file_location("release_notes", Path(__file__).with_name("release-notes.py"))
notes = importlib.util.module_from_spec(spec)
spec.loader.exec_module(notes)


class ReleaseNotesTests(unittest.TestCase):
    def test_desktop_readme_tracks_source_and_downloads_track_publication(self):
        data = notes.read_changelog()
        readme = (notes.ROOT / "README.md").read_text(encoding="utf-8")
        manifest = (notes.ROOT / "Cargo.toml").read_text(encoding="utf-8")
        self.assertEqual(re.search(r'^version = "([^"]+)"', manifest, re.M)[1], data["releases"][0]["version"])
        self.assertTrue(readme == notes.sync_readme(readme, data),
                        "Refresh README.md with python3 -B scripts/release-notes.py --sync-readme")
        downloads = readme.split("## Desktop changelog", 1)[0]
        self.assertIn("https://github.com/gokcol/Ashina/releases/latest)", downloads)
        self.assertIn("https://apps.microsoft.com/detail/9MXR0WLW42XT)", downloads)
        self.assertNotRegex(downloads, r"/releases/(?:download/|tag/v)")

    def test_sync_only_replaces_the_marked_section(self):
        data = {"releases": [{"version": "5.0.2", "changes": ["Fresh notes."]}]}
        source = "Intro\n<!-- desktop-notes:start -->old<!-- desktop-notes:end -->\nGuide"
        synced = notes.sync_readme(source, data)
        self.assertEqual(synced, source.replace("old", "\n### Ashina 5.0.2\n\n- Fresh notes.\n"))
        self.assertEqual(notes.sync_readme(synced, data), synced)
        for invalid in ["Intro", source + source, source.replace("start", "end")]:
            with self.assertRaises(ValueError):
                notes.sync_readme(invalid, data)

    def test_shared_notes_and_unreleased_separation(self):
        data = {"unreleased": ["Not published"], "releases": [{"version": "2.4.2", "changes": ["Saved text stays readable."]}]}
        github, store = notes.render(data, "2.4.2")
        self.assertIn("Saved text stays readable.", github)
        self.assertIn("Saved text stays readable.", store)
        self.assertNotIn("Not published", github + store)
        with self.assertRaises(ValueError):
            notes.render(data, "2.4.3")

    def test_bundled_release_entries_are_exportable(self):
        data = notes.read_changelog()
        for release in data["releases"]:
            github, store = notes.render(data, release["version"])
            self.assertTrue(github)
            self.assertLessEqual(len(store), 1500)


if __name__ == "__main__":
    unittest.main()
