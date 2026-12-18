#!/usr/bin/env python3
"""Tests of the carried sources (vendor_libs.py), their `[patch]` entries (rebrand.py apply_vendor) and
the refresh after an upstream merge (sync.py), against a library repository made here: two revisions, a
crate that only a dev-dependency names, a nested crate, and a crate the second revision drops.

  python3 facthory/test_vendor_libs.py
"""

from __future__ import annotations

import shutil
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
        # What render.py --attribution does for the carried sources: one line per copy, with its revision.
        write(self.repo / "facthory" / "icons" / "render.py", """
            import pathlib
            root = pathlib.Path(__file__).resolve().parents[2]
            rev = (root / "third_party/lib/REVISION").read_text().strip()
            (root / "ATTRIBUTION.md").write_text(f"carried third_party/lib at {rev}\\n")
        """)
        write(self.repo / "ATTRIBUTION.md", "carried\n")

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

    def test_an_archive_with_the_same_members_is_left_alone(self) -> None:
        """liblzma differs between machines: bytes are not compared, members are."""
        self.pin(self.first, "lib-core")
        vendor_libs.run()
        a = self.repo / "third_party/lib/source.tar.xz"
        with tarfile.open(a, "r:xz") as t:
            items = [(m, t.extractfile(m).read() if m.isreg() else None) for m in t]
        import io, lzma
        buf = io.BytesIO()
        with lzma.open(buf, "wb", preset=9 | lzma.PRESET_EXTREME, check=lzma.CHECK_CRC32) as xz, tarfile.open(fileobj=xz, mode="w", format=tarfile.GNU_FORMAT) as t:
            for m, data in items:
                t.addfile(m, io.BytesIO(data) if data is not None else None)
        a.write_bytes(buf.getvalue())
        other = a.read_bytes()
        vendor_libs.run()
        self.assertEqual(a.read_bytes(), other, "the machine's own compression is kept when the members are the same")
        self.assertEqual(vendor_libs.run(check=True), 0)

    def test_check_fails_when_the_archive_is_not_what_was_recorded(self) -> None:
        self.pin(self.first, "lib-core")
        vendor_libs.run()
        a = self.repo / "third_party/lib/source.tar.xz"
        with tarfile.open(a, "r:xz") as t:
            items = [(m, t.extractfile(m).read() if m.isreg() else None) for m in t]
        import io, lzma
        with lzma.open(a, "wb") as xz, tarfile.open(fileobj=xz, mode="w") as t:
            for m, data in items:
                if m.name.endswith("core/src/lib.rs"):
                    data = b"pub const NAME: &str = \"edited\";\n"
                    m.size = len(data)
                t.addfile(m, io.BytesIO(data) if data is not None else None)
        self.assertEqual(vendor_libs.run(check=True), 1)
        vendor_libs.run()
        self.assertEqual(vendor_libs.run(check=True), 0)

    def test_markers_and_untracked_files_of_a_checkout_are_not_carried(self) -> None:
        """A cargo checkout has a root .cargo-ok upstream does not: the same revision must give the same members from any source."""
        self.pin(self.second, "lib-core")
        (self.lib / ".cargo-ok").write_text("{}")
        (self.lib / "crates" / "core" / "stray.txt").write_text("x")
        vendor_libs.run(given={"lib": str(self.lib)})
        names = set(members(self.repo / "third_party/lib"))
        self.assertNotIn(".cargo-ok", names)
        self.assertNotIn("crates/core/stray.txt", names)
        one = (self.repo / "third_party/lib/MEMBERS").read_text()
        (self.repo / "third_party/lib/MEMBERS").unlink()
        shutil.rmtree(self.repo / "third_party/lib")
        vendor_libs.run()  # a fresh clone
        self.assertEqual((self.repo / "third_party/lib/MEMBERS").read_text(), one)

    def test_from_takes_the_checkout_of_each_vendor_by_name(self) -> None:
        self.pin(self.second, "lib-core")
        self.assertEqual(vendor_libs.run(given={"nope": str(self.lib)}), 1, "a name no [[vendor]] has is an error")
        self.assertEqual(vendor_libs.run(given={"lib": str(self.lib)}), 0)
        self.assertEqual(vendor_libs.run(check=True, given={"lib": str(self.lib)}), 0, "and the archive is compared to a fresh build of it")

    def test_apply_refuses_a_copy_that_is_not_the_locked_revision(self) -> None:
        self.pin(self.first, "lib-core")
        vendor_libs.run()
        self.pin(self.second, "lib-core")
        with self.assertRaises(rebrand.BrandError):
            rebrand.apply()

    def test_a_crate_the_revision_does_not_have_is_an_error(self) -> None:
        self.pin(self.second, "lib-core", "lib-unused")
        self.assertEqual(vendor_libs.run(), 1)

    def test_sync_commits_the_refreshed_copy_apart_from_the_merge(self) -> None:
        self.pin(self.first, "lib-core")
        vendor_libs.run()
        sync.refresh_vendor("v0.0.0")
        git(self.repo, "add", "-A")
        git(self.repo, "commit", "-q", "-m", "carried", "--allow-empty")
        self.pin(self.second, "lib-core")  # what a merged upstream release does to Cargo.lock
        git(self.repo, "add", "-A")
        git(self.repo, "commit", "-q", "-m", "merge")
        moved = sync.refresh_vendor("v9.9.9")
        self.assertEqual(moved, ["third_party/lib"])
        self.assertIn("Carried sources at the revisions upstream v9.9.9 pins", git(self.repo, "log", "-1", "--format=%s"))
        self.assertEqual((self.repo / "third_party/lib/REVISION").read_text().strip(), self.second)
        self.assertIn("ATTRIBUTION.md", git(self.repo, "show", "--name-only", "--format=", "HEAD").split(), "the attribution is written again in the same commit")
        self.assertIn(self.second, (self.repo / "ATTRIBUTION.md").read_text())
        before = git(self.repo, "rev-parse", "HEAD")
        self.assertEqual(sync.refresh_vendor("v9.9.9"), [], "a second run finds nothing to do")
        self.assertEqual(git(self.repo, "rev-parse", "HEAD"), before)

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
