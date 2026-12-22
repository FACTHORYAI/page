#!/usr/bin/env python3
"""version.py: our own number on top of upstream's, and the release notes that say both.

  python3 facthory/test_version.py
"""

from __future__ import annotations

import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import version  # noqa: E402

OURS = {"version": "0.21.1", "upstream": "0.21.0"}
HERE = Path(__file__).resolve().parent


class Version(unittest.TestCase):
    def test_our_number_counts_on_the_upstream_version_it_was_given_for(self) -> None:
        self.assertEqual(version.resolve("0.21.0", None), ("0.21.0", "0.21.0"))
        self.assertEqual(version.resolve("0.21.0", OURS), ("0.21.1", "0.21.0"))
        self.assertEqual(version.resolve("0.21.1", OURS, branded=True), ("0.21.1", "0.21.0"))

    def test_a_higher_upstream_version_takes_over(self) -> None:
        for cargo in ("0.21.2", "0.22.0", "1.0.0"):
            self.assertEqual(version.resolve(cargo, OURS), (cargo, cargo))

    def test_an_upstream_version_we_have_taken_or_passed_stops_the_build(self) -> None:
        with self.assertRaisesRegex(version.VersionError, 'upstream = "0.21.1".*above 0.21.1'):
            version.resolve("0.21.1", OURS)
        with self.assertRaisesRegex(version.VersionError, 'upstream = "0.21.1".*above 0.21.3'):
            version.resolve("0.21.1", {"version": "0.21.3", "upstream": "0.21.0"})

    def test_a_number_that_the_apps_would_not_take_is_refused(self) -> None:
        for bad in ("0.21.0", "0.20.9", "0.21.1-1", "0.21"):
            with self.assertRaises(version.VersionError):
                version.resolve("0.21.0", {"version": bad, "upstream": "0.21.0"})

    def test_this_tree_has_a_version_and_the_notes_name_both(self) -> None:
        ours, upstream = version.of_tree()
        with tempfile.TemporaryDirectory() as d:
            dist = Path(d)
            (dist / f"app-{ours}-macos-universal.dmg").write_bytes(b"dmg")
            subprocess.run([sys.executable, str(HERE / "release.py"), d, ours, "FACTHORYAI/app"], check=True, capture_output=True)
            notes = (dist / "NOTES.md").read_text(encoding="utf-8")
            feed = json.loads((dist / "release-files" / "latest.json").read_text(encoding="utf-8"))
        self.assertEqual(feed["version"], ours)
        first = notes.splitlines()[0]
        self.assertRegex(first, rf"^Facthory \w+ {ours}, based on \w+ {upstream} by ")
        self.assertIn(f"/releases/tag/v{upstream})", first)
        if ours != upstream:
            self.assertNotIn(f"/releases/tag/v{ours})", notes)
            self.assertIn("What is new in this version", notes)


if __name__ == "__main__":
    unittest.main()
