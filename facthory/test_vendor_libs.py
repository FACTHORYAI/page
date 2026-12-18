#!/usr/bin/env python3
"""Tests of the carried sources (vendor_libs.py), their `[patch]` entries (rebrand.py apply_vendor) and
the refresh after an upstream merge (sync.py), against a library repository made here: two revisions, a
crate that only a dev-dependency names, a nested crate, and a crate the second revision drops.

  python3 facthory/test_vendor_libs.py
"""

from __future__ import annotations

import subprocess
import sys
import tarfile
import tempfile
import textwrap
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import rebrand  # noqa: E402
import sync  # noqa: E402
import vendor_libs  # noqa: E402


def git(cwd: Path, *args: str) -> str:
    return subprocess.run(
        ["git", "-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false", *args],
        cwd=cwd, check=True, capture_output=True, text=True,
    ).stdout.strip()


def write(path: Path, text: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(textwrap.dedent(text).lstrip("\n"), encoding="utf-8")


def library(root: Path) -> tuple[str, str]:
    """A repository of three crates: `core` (used), `kit` (named by core's dev-dependencies) and `unused`;
    its second revision drops `unused` and changes `core`. Returns the two revisions."""
    root.mkdir(parents=True)
    git(root, "init", "-q")
    write(root / "Cargo.toml", '[workspace]\nmembers = ["crates/*"]\n[workspace.package]\nedition = "2024"\n')
    write(root / "LICENSE-MIT", "MIT\n")
    write(root / "assets" / "big.bin", "not carried\n")
    write(root / "crates" / "core" / "Cargo.toml", '[package]\nname = "lib-core"\nversion = "0.1.0"\nedition.workspace = true\n[dev-dependencies]\nlib-kit = { path = "../kit" }\n')
    write(root / "crates" / "core" / "src" / "lib.rs", "pub const NAME: &str = \"first\";\n")
    write(root / "crates" / "kit" / "Cargo.toml", '[package]\nname = "lib-kit"\nversion = "0.1.0"\nedition.workspace = true\n')
    write(root / "crates" / "kit" / "src" / "lib.rs", "")
    write(root / "crates" / "unused" / "Cargo.toml", '[package]\nname = "lib-unused"\nversion = "0.1.0"\nedition.workspace = true\n')
    write(root / "crates" / "unused" / "src" / "lib.rs", "")
    git(root, "add", "-A")
    git(root, "commit", "-q", "-m", "one")
    first = git(root, "rev-parse", "HEAD")
    write(root / "crates" / "core" / "src" / "lib.rs", "pub const NAME: &str = \"second\";\n")
    git(root, "rm", "-rq", "crates/unused")
    git(root, "add", "-A")
    git(root, "commit", "-q", "-m", "two")
    return first, git(root, "rev-parse", "HEAD")


def members(d: Path) -> dict[str, str]:
    """The files of a carried archive, name to text."""
    out = {}
    with tarfile.open(d / "source.tar.xz", "r:xz") as t:
        for m in t:
            if m.isreg():
                out[m.name] = t.extractfile(m).read().decode()
    return out


def lock(url: str, rev: str, *names: str) -> str:
    return "".join(
        f'[[package]]\nname = "{n}"\nversion = "0.1.0"\nsource = "git+{url}?rev={rev}#{rev}"\n\n' for n in names
    )


class Carried(unittest.TestCase):
    def setUp(self) -> None:
        self._tmp = tempfile.TemporaryDirectory()
        self.tmp = Path(self._tmp.name)
        self.addCleanup(self._tmp.cleanup)
        self.lib = self.tmp / "lib"
        self.first, self.second = library(self.lib)
        self.url = f"file://{self.lib}"
        self.repo = self.tmp / "repo"
        self.repo.mkdir()
        git(self.repo, "init", "-q")
        write(self.repo / "facthory" / "brand.toml", f'[brand]\nname = "T"\n[[vendor]]\nurl = "{self.url}"\ndir = "third_party/lib"\n')
        write(self.repo / "Cargo.toml", f'[workspace]\nmembers = ["app"]\n[patch.crates-io]\nlib-kit = {{ git = "{self.url}", rev = "{self.first}" }}\n')
        for mod in (vendor_libs, rebrand, sync):
            mod.ROOT = self.repo

    def pin(self, rev: str, *names: str) -> None:
        write(self.repo / "Cargo.lock", "version = 4\n\n" + lock(self.url, rev, *names))

    def test_carries_the_closure_and_the_root_files_at_the_pinned_revision(self) -> None:
        self.pin(self.first, "lib-core", "lib-kit")
        vendor_libs.run()
        d = self.repo / "third_party" / "lib"
        self.assertEqual((d / "REVISION").read_text().strip(), self.first)
        files = members(d)
        self.assertIn("crates/core/src/lib.rs", files)
        self.assertIn("crates/kit/Cargo.toml", files)
        self.assertIn("Cargo.toml", files)
        self.assertTrue((d / "LICENSE-MIT").is_file(), "the licence stays readable beside the archive")
        self.assertFalse([n for n in files if n.startswith("crates/unused")], "a crate nothing names is not carried")
        self.assertFalse([n for n in files if n.startswith("assets")], "nor are an application repository's assets")
        self.assertIn('"first"', files["crates/core/src/lib.rs"])

    def test_the_archive_is_the_same_bytes_every_time(self) -> None:
        self.pin(self.first, "lib-core")
        vendor_libs.run()
        one = (self.repo / "third_party/lib/source.tar.xz").read_bytes()
        vendor_libs.run()
        self.assertEqual(one, (self.repo / "third_party/lib/source.tar.xz").read_bytes())

    def test_a_dev_dependency_comes_with_its_crate(self) -> None:
        self.pin(self.first, "lib-core")
        vendor_libs.run()
        self.assertIn("crates/kit/Cargo.toml", members(self.repo / "third_party/lib"))

    def test_check_fails_when_the_lock_moved_and_a_refresh_brings_the_copy_along(self) -> None:
        self.pin(self.first, "lib-core")
        vendor_libs.run()
        self.assertEqual(vendor_libs.run(check=True), 0)
        self.pin(self.second, "lib-core")
        self.assertEqual(vendor_libs.run(check=True), 1)
        vendor_libs.run()
        d = self.repo / "third_party/lib"
        self.assertEqual((d / "REVISION").read_text().strip(), self.second)
        files = members(d)
        self.assertIn('"second"', files["crates/core/src/lib.rs"])
        self.assertFalse([n for n in files if n.startswith("crates/unused")])
        self.assertEqual(vendor_libs.run(check=True), 0)

    def test_a_crate_the_revision_does_not_have_is_an_error(self) -> None:
        self.pin(self.second, "lib-core", "lib-unused")
        self.assertEqual(vendor_libs.run(), 1)

    def test_sync_commits_the_refreshed_copy_apart_from_the_merge(self) -> None:
        self.pin(self.first, "lib-core")
        vendor_libs.run()
        git(self.repo, "add", "-A")
        git(self.repo, "commit", "-q", "-m", "carried")
        self.pin(self.second, "lib-core")  # what a merged upstream release does to Cargo.lock
        git(self.repo, "add", "-A")
        git(self.repo, "commit", "-q", "-m", "merge")
        moved = sync.refresh_vendor("v9.9.9")
        self.assertEqual(moved, ["third_party/lib"])
        self.assertIn("Carried sources at the revisions upstream v9.9.9 pins", git(self.repo, "log", "-1", "--format=%s"))
        self.assertEqual((self.repo / "third_party/lib/REVISION").read_text().strip(), self.second)
        self.assertEqual(sync.refresh_vendor("v9.9.9"), [], "a second run finds nothing to do")

    def test_patch_entries_point_the_git_dependencies_into_the_copy(self) -> None:
        self.pin(self.first, "lib-core", "lib-kit")
        vendor_libs.run()
        brand = {"vendor": [{"url": self.url, "dir": "third_party/lib"}]}
        rebrand.apply_vendor(brand)
        text = (self.repo / "Cargo.toml").read_text()
        self.assertIn('lib-kit = { path = "third_party/lib/src/crates/kit" }', text)
        self.assertTrue((self.repo / "third_party/lib/src/crates/kit/Cargo.toml").is_file(), "unpacked")
        self.assertIn(f'[patch."{self.url}"]', text)
        self.assertIn('lib-core = { path = "third_party/lib/src/crates/core" }', text)
        self.assertEqual(text.count('lib-kit = { path'), 1, "a crate patched through crates-io is not patched twice")
        self.assertIn('exclude = ["third_party"]', text)
        self.assertNotIn("git =", text, "no git dependency on the carried repository is left")


if __name__ == "__main__":
    unittest.main()
