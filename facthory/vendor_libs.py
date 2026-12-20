#!/usr/bin/env python3
"""Carry the upstream git dependencies' source in this repository, unmodified.

Upstream's apps build against craft-libs (and a few other storytold repositories) as git
dependencies, so their source never passes through rebrand.py and the strings in it (help
texts, format identifiers, panic locations) reach our binaries under upstream's names. The
brand owns what ships, so the source comes into the repository at exactly the revision Cargo.lock
pins, and rebrand.py builds against that copy through `[patch]` path entries (brand.toml
[[vendor]]) and brands it like the rest.

The copy is pristine: the crates a build uses and those they name as dependencies of any kind
(cargo loads those manifests with the repository's workspace), as upstream has them, plus the
files of the repository's root (workspace manifest, licences, NOTICE, ATTRIBUTION.md) and its
`licenses/` directory. Nothing in it is edited; every change is a rule or a token in brand.toml.

It is kept as one archive, `<dir>/source.tar.xz`, which rebrand.py unpacks into `<dir>/src/` when
it brands a tree. As plain files it would put thousands of upstream's images, fonts and Rust
files in front of every tool that reads the repository (upstream's own asset check, code
scanning, dependency graphs). Beside the archive, in the open: REVISION (the commit) and the
licence, NOTICE and ATTRIBUTION files of the repository's root, as upstream wrote them. The
archive is deterministic (sorted, no owners, no times), so one revision gives one set of bytes.

  python3 facthory/vendor_libs.py              bring each [[vendor]] to the revision Cargo.lock pins
  python3 facthory/vendor_libs.py --check      fail when a copy is not the revision Cargo.lock pins, or its
                                               archive is not what REVISION and MEMBERS say (rebrand.py
                                               apply runs it first); with a checkout at hand (--from, or
                                               cargo's own) the archive is compared to a fresh build too
  python3 facthory/vendor_libs.py --from NAME=DIR
                                               take the source of the [[vendor]] whose directory is
                                               third_party/NAME from a checkout of that revision (repeat
                                               for each; default: cargo's own checkout, else a clone)

Beside REVISION, MEMBERS holds the SHA-256 of the archive's members (names, modes, contents), which
does not depend on the liblzma that compressed it. The file list is what `git ls-files` says of the
checkout, so a cargo checkout's marker files are not in it and one revision gives the same members
from any clone.
"""

from __future__ import annotations

import argparse
import hashlib
import lzma
import os
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
REV_FILE = "REVISION"
MEMBERS_FILE = "MEMBERS"
ARCHIVE = "source.tar.xz"
# The files of the repository's root that stay readable beside the archive.
NOTICES = ("LICENSE", "NOTICE", "COPYING", "ATTRIBUTION.md")


class VendorError(Exception):
    pass


def brand() -> dict:
    with (ROOT / "facthory" / "brand.toml").open("rb") as f:
        return tomllib.load(f)


def locked(url: str) -> tuple[str | None, set[str]]:
    """The revision Cargo.lock pins for the git url, and the names of the packages taken from it."""
    lock = tomllib.loads((ROOT / "Cargo.lock").read_text(encoding="utf-8"))
    pat = re.compile(r"^git\+" + re.escape(url) + r"(?:\.git)?\?rev=[0-9a-f]+#([0-9a-f]{40})$")
    revs, names = set(), set()
    for p in lock.get("package", []):
        m = pat.match(p.get("source", ""))
        if m:
            revs.add(m.group(1))
            names.add(p["name"])
    if len(revs) > 1:
        raise VendorError(f"Cargo.lock pins {url} at {len(revs)} revisions ({', '.join(sorted(revs))}); one is expected")
    # Crates the root manifest patches in from the same repository are carried too, used or not.
    manifest = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))
    for n, spec in manifest.get("patch", {}).get("crates-io", {}).items():
        if isinstance(spec, dict) and spec.get("git", "").removesuffix(".git") == url:
            names.add(spec.get("package", n))
    return (revs.pop() if revs else None), names


def package_name(manifest: Path) -> str | None:
    try:
        return tomllib.loads(manifest.read_text(encoding="utf-8")).get("package", {}).get("name")
    except (OSError, tomllib.TOMLDecodeError):
        return None


def source_checkout(url: str, rev: str, given: str | None, tmp: Path) -> Path:
    if given:
        d = Path(given)
    else:
        d = None
        repo = url.rstrip("/").rsplit("/", 1)[-1].removesuffix(".git")
        for cand in (Path.home() / ".cargo" / "git" / "checkouts").glob(f"{repo}-*/{rev[:7]}"):
            d = cand
            break
        if d is None:
            d = tmp / "src"
            subprocess.run(["git", "clone", "--quiet", "--no-checkout", url, str(d)], check=True)
            subprocess.run(["git", "checkout", "--quiet", rev], cwd=d, check=True)
    head = subprocess.run(["git", "rev-parse", "HEAD"], cwd=d, capture_output=True, text=True)
    if head.returncode == 0 and head.stdout.strip() != rev:
        raise VendorError(f"{d} is at {head.stdout.strip()}, not {rev}")
    return d


def crate_dirs(root: Path) -> dict[str, Path]:
    """Package name -> directory, for every package below root (not descending into a package's own tree)."""
    found: dict[str, Path] = {}
    for d, subs, files in os.walk(root):
        subs[:] = [x for x in sorted(subs) if x not in (".git", "target")]
        if "Cargo.toml" in files:
            n = package_name(Path(d) / "Cargo.toml")
            if n and Path(d) != root:
                found.setdefault(n, Path(d))
                subs[:] = []
    return found


def closure(src: Path, where: dict[str, Path], names: set[str]) -> set[str]:
    """The crates a build needs and every crate of the repository that those crates name as a
    dependency of any kind (dev and optional ones too): cargo loads the manifest of each of those
    when it reads the repository's workspace, so a copy without them would not load."""
    ws = tomllib.loads((src / "Cargo.toml").read_text(encoding="utf-8")).get("workspace", {}).get("dependencies", {})
    manifests = {n: tomllib.loads((where[n] / "Cargo.toml").read_text(encoding="utf-8")) for n in where}
    seen: set[str] = set()
    todo = sorted(names)
    while todo:
        n = todo.pop()
        if n in seen or n not in manifests:
            continue
        seen.add(n)
        tables = [manifests[n]] + list(manifests[n].get("target", {}).values())
        for t in tables:
            for sec in ("dependencies", "dev-dependencies", "build-dependencies"):
                for key, spec in t.get(sec, {}).items():
                    real = spec.get("package", key) if isinstance(spec, dict) else key
                    if isinstance(spec, dict) and spec.get("workspace") and isinstance(ws.get(key), dict):
                        real = ws[key].get("package", key)
                    if real in where:
                        todo.append(real)
    return seen


def wanted(src: Path, keep: set[Path]) -> list[Path]:
    """The files of the copy, sorted: the root's files, its `licenses` directory, the crates in
    `keep` whole, and the manifests and notes of the directories on the way to them."""
    out: set[Path] = set()

    def walk(d: Path) -> None:
        for item in sorted(d.iterdir()):
            if item.name in (".git", "target"):
                continue
            if item.is_dir() and not item.is_symlink():
                if item in keep or (d == src and item.name == "licenses"):
                    for p in item.rglob("*"):
                        if (p.is_file() or p.is_symlink()) and ".git" not in p.relative_to(src).parts:
                            out.add(p)
                elif any(k.is_relative_to(item) for k in keep):
                    walk(item)
            elif d == src or item.suffix in (".md", ".toml") or item.name.startswith(("LICENSE", "NOTICE", "COPYING")):
                out.add(item)

    walk(src)
    out = {p for p in out if p.name != ".cargo-ok"}
    tracked = subprocess.run(["git", "ls-files", "-z"], cwd=src, capture_output=True)
    if tracked.returncode == 0 and tracked.stdout:
        names = {src / n for n in tracked.stdout.decode("utf-8", "surrogateescape").split("\0") if n}
        out = {p for p in out if p in names}
    return sorted(out)


def write_archive(src: Path, files: list[Path], archive: Path) -> None:
    """One deterministic tarball: sorted, no owners, no times, modes 0644 and 0755."""
    with lzma.open(archive, "wb", format=lzma.FORMAT_XZ, check=lzma.CHECK_CRC64, preset=6) as xz:
        with tarfile.open(fileobj=xz, mode="w", format=tarfile.GNU_FORMAT) as tar:
            for f in files:
                info = tar.gettarinfo(str(f), arcname=f.relative_to(src).as_posix())
                info.uid = info.gid = 0
                info.uname = info.gname = ""
                info.mtime = 0
                if info.isfile():
                    info.mode = 0o755 if f.stat().st_mode & 0o111 else 0o644
                    with f.open("rb") as fh:
                        tar.addfile(info, fh)
                else:
                    tar.addfile(info)


def members(archive: Path) -> dict[str, tuple[int, str]]:
    """What an archive holds: member name -> (mode, SHA-256 of the contents or of the link target)."""
    out: dict[str, tuple[int, str]] = {}
    with tarfile.open(archive, "r:xz") as tar:
        for m in tar:
            if m.isreg():
                out[m.name] = (m.mode, hashlib.sha256(tar.extractfile(m).read()).hexdigest())
            elif m.issym():
                out[m.name] = (m.mode, "->" + m.linkname)
    return out


def digest(m: dict[str, tuple[int, str]]) -> str:
    h = hashlib.sha256()
    for name in sorted(m):
        h.update(f"{m[name][0]:o} {m[name][1]} {name}\n".encode("utf-8", "surrogateescape"))
    return h.hexdigest()


def vendor_one(conf: dict, given: Path | None, check_only: bool) -> bool:
    """Bring the copy to the revision Cargo.lock pins (or check it is). True when the archive's
    members changed; an archive whose members are the same is left as it is, whatever liblzma wrote."""
    url, dest = conf["url"], ROOT / conf["dir"]
    rev, names = locked(url)
    if rev is None:
        raise VendorError(f"Cargo.lock pins nothing from {url}; drop its [[vendor]] entry")
    have = (dest / REV_FILE).read_text(encoding="utf-8").strip() if (dest / REV_FILE).exists() else None
    if check_only:
        if have != rev or not (dest / ARCHIVE).is_file():
            raise VendorError(f"{conf['dir']} is at {have}, Cargo.lock pins {rev}: run facthory/vendor_libs.py")
        held = digest(members(dest / ARCHIVE))
        said = (dest / MEMBERS_FILE).read_text(encoding="utf-8").strip() if (dest / MEMBERS_FILE).exists() else None
        if held != said:
            raise VendorError(f"{conf['dir']}/{ARCHIVE} does not hold what {MEMBERS_FILE} says (edited by hand?): run facthory/vendor_libs.py")
        fresh = given or next(iter((Path.home() / ".cargo" / "git" / "checkouts").glob(f"{url.rstrip('/').rsplit('/', 1)[-1].removesuffix('.git')}-*/{rev[:7]}")), None)
        if fresh is not None:
            with tempfile.TemporaryDirectory() as t:
                built = build(url, rev, names, fresh, Path(t))
                if digest(members(built)) != held:
                    raise VendorError(f"{conf['dir']}/{ARCHIVE} is not what {rev[:12]} holds: run facthory/vendor_libs.py")
        print(f"{conf['dir']}: {rev[:12]} ({len(names)} crates)")
        return False
    with tempfile.TemporaryDirectory() as t:
        built = build(url, rev, names, given, Path(t))
        new = members(built)
        same = have == rev and (dest / ARCHIVE).is_file() and digest(members(dest / ARCHIVE)) == digest(new)
        if not same:
            if dest.exists():
                shutil.rmtree(dest)
            dest.mkdir(parents=True)
            shutil.copy2(built, dest / ARCHIVE)
            (dest / REV_FILE).write_text(rev + "\n", encoding="utf-8")
            (dest / MEMBERS_FILE).write_text(digest(new) + "\n", encoding="utf-8")
            src = built.parent / "src"
            for f in sorted(src.iterdir()) if src.is_dir() else []:
                if f.is_file() and f.name.startswith(NOTICES):
                    shutil.copy2(f, dest / f.name)
        size = (dest / ARCHIVE).stat().st_size / (1024 * 1024)
        print(f"{conf['dir']}: {rev[:12]}, {len(names)} crates used, {len(new)} files, {size:.0f} MB" + ("" if not same else " (unchanged)"))
        return not same


def build(url: str, rev: str, names: set[str], given: Path | None, tmp: Path) -> Path:
    """The archive of the revision's carried files, built in `tmp`; its root notice files are copied
    to tmp/src/ for the caller."""
    src = source_checkout(url, rev, str(given) if given else None, tmp)
    where = crate_dirs(src)
    missing = sorted(names - where.keys())
    if missing:
        raise VendorError(f"Cargo.lock names packages of {url} that the revision does not have: {', '.join(missing)}")
    keep = {where[n] for n in closure(src, where, names)}
    files = wanted(src, keep)
    out = tmp / "out"
    (out / "src").mkdir(parents=True)
    for f in sorted(src.iterdir()):
        if f.is_file() and f.name.startswith(NOTICES):
            shutil.copy2(f, out / "src" / f.name)
    write_archive(src, files, out / ARCHIVE)
    return out / ARCHIVE


def run(check: bool = False, given: dict[str, str] | None = None) -> int:
    try:
        confs = brand().get("vendor", [])
        known = {Path(c["dir"]).name for c in confs}
        for name in (given or {}):
            if name not in known:
                raise VendorError(f"--from {name}=...: no [[vendor]] in third_party/{name} (have {', '.join(sorted(known))})")
        for conf in confs:
            d = (given or {}).get(Path(conf["dir"]).name)
            vendor_one(conf, Path(d) if d else None, check)
    except VendorError as e:
        print(f"error: {e}", file=sys.stderr)
        return 1
    return 0


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--check", action="store_true")
    ap.add_argument("--from", dest="given", action="append", metavar="NAME=DIR", help="a checkout of the pinned revision of third_party/NAME")
    args = ap.parse_args()
    given: dict[str, str] = {}
    for item in args.given or []:
        name, eq, d = item.partition("=")
        if not eq:
            only = [Path(c["dir"]).name for c in brand().get("vendor", [])]
            if len(only) != 1:
                ap.error(f"--from takes NAME=DIR when there are several vendors ({', '.join(only)})")
            name, d = only[0], item
        given[name] = d
    return run(args.check, given or None)


if __name__ == "__main__":
    sys.exit(main())
