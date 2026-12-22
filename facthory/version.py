#!/usr/bin/env python3
"""The version this tree releases: upstream's, or a number of our own on top of it.

  python3 facthory/version.py             the version of the release
  python3 facthory/version.py --upstream  the upstream version it is based on

Cargo.toml keeps upstream's number, so releases merge cleanly. A fix of ours that cannot wait for
upstream's next release gets the next patch number, in brand.toml:

  [release]
  version = "0.21.1"
  upstream = "0.21.0"

rebrand.py writes it into the branded Cargo.toml, the release workflow names the release by it, and
release.py says both numbers in the notes. `upstream` is the version in Cargo.toml it was given for:

- Upstream releases a higher number: that one counts and the table is out of date; remove it.
- Upstream releases our number, or one below it: this fails, and so does the check of the pull
  request that merges it. Our release has taken that number (tags can't be moved, and the apps
  only take a higher one), so give `version` the next free number and `upstream` the new one.
"""

from __future__ import annotations

import re
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
STAMP = ".facthory-branded"  # rebrand.py: the tree is branded, and Cargo.toml has the release's number


class VersionError(Exception):
    pass


def parts(version: str) -> tuple[int, ...]:
    if not re.fullmatch(r"\d+\.\d+\.\d+", version):
        raise VersionError(f"{version!r} is not major.minor.patch, which the updater needs")
    return tuple(int(p) for p in version.split("."))


def resolve(cargo: str, release: dict | None, branded: bool = False) -> tuple[str, str]:
    """(the release's version, upstream's) for Cargo.toml's version and brand.toml's [release]."""
    parts(cargo)
    if not release:
        return cargo, cargo
    ours, based_on = release["version"], release["upstream"]
    if parts(ours) <= parts(based_on):
        raise VersionError(f"[release] version {ours} is not higher than the upstream version {based_on} it is based on")
    if branded and cargo == ours:
        return ours, based_on
    if cargo == based_on:
        return ours, cargo
    if parts(cargo) > parts(ours):
        return cargo, cargo
    raise VersionError(
        f"upstream is at {cargo} now, and [release] in facthory/brand.toml gives {ours} on top of {based_on}: "
        f"set upstream = \"{cargo}\" and version to the next free number, above {max(ours, cargo, key=parts)}"
    )


def of_tree(root: Path = ROOT) -> tuple[str, str]:
    cargo = tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8"))["workspace"]["package"]["version"]
    brand = tomllib.loads((root / "facthory" / "brand.toml").read_text(encoding="utf-8"))
    return resolve(cargo, brand.get("release"), (root / STAMP).exists())


def main() -> int:
    if sys.argv[1:] not in ([], ["--upstream"]):
        print(__doc__, file=sys.stderr)
        return 2
    try:
        version, upstream = of_tree()
    except VersionError as e:
        print(f"error: {e}", file=sys.stderr)
        return 1
    print(upstream if sys.argv[1:] else version)
    return 0


if __name__ == "__main__":
    sys.exit(main())
