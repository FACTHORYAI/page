# Facthory Page: the Facthory patch set

This repository is a downstream distribution of
[WordCraft](https://github.com/storytold/wordcraft): `main` is WordCraft's history plus the files
listed here, and every WordCraft release is merged into it. Nothing in WordCraft's own files is
edited in the repository; the brand is applied to a fresh checkout when the app is built, so
upstream merges never conflict with it.

## The patch set

Files Facthory adds to upstream's tree, and nothing else:

| Path | What it is |
| ---- | ---------- |
| `facthory/brand.toml` | The brand as data: names, app ids, links, publisher, the exact edits, the installer GUID namespace, the mark check |
| `facthory/rebrand.py` | Applies `brand.toml` to a checkout (`apply`) and checks shipped files for upstream marks (`check`) |
| `facthory/icons/page.svg` | The Facthory Page icon's glyph: with icons' `notepad-text` in its Chrome style (MIT, `LICENSE-withicons.txt`), recoloured; the source of the icon files, never edited |
| `facthory/icons/page-macos.svg`, `facthory/icons/page-flat.svg`, `facthory/icons/page-layer.svg`, `facthory/icons/page-layer-light.svg` | Written by `facthory/icons/fit.py` from that glyph: on Apple's grid (an 824 of 1024 tile, the glyph at about 75% of its width) for the `.icns`, free-form at 88% of the canvas, cut-outs transparent, for Windows, Linux and the scalable icon, and the glyph alone on a transparent canvas, at the same share of it, as the layer of the macOS 26 icon: `page-layer.svg` as it is (pale, for the dark appearance) and `page-layer-light.svg` with the colours of its gradients moved to the darker end of the same hue (for the light appearance) |
| `facthory/icons/LICENSE-withicons.txt` | The glyph's MIT licence; `render.py` copies its text into `ATTRIBUTION.md`, which the packages ship |
| `facthory/icons/fit.py` | Measures the glyph and fits it to each platform's icon frame (see Icons) |
| `facthory/icons/render.py` | Renders the icon set (`facthory/icons/app-icon/`, committed: `.icns`, `.ico`, hicolor PNGs, the scalable icon, the Icon Composer bundle `<base>.icon` of the macOS 26 icon, and the Facthory mark for the About box in a light and a dark file) with resvg, and credits it in `ATTRIBUTION.md` |
| `facthory/icons/proof.py`, `facthory/icons/proof/` | The contact sheets of the icon: `page.png` (main's old icon beside the new one, light and dark tiles, backed and unbacked cut-outs, light and dark grounds, 2x) and `page-appearances.png` (the macOS 26 icon's light and dark appearances composed from the `.icon` as it ships, simulations of the tinted and clear styles, a grid check) |
| `facthory/appicon.py`, `facthory/test_appicon.py` | Compiles the `.icon` into `Assets.car` with the pinned Xcode's `actool`, puts it in the macOS bundle with `CFBundleIconName`, and checks the car's variants, the bundle and the `.icns` fallback; `install_check.py` runs the same check on the installed app (see Icons) |
| `facthory/icons/brand/` | Facthory's own marks (mark, mono mark, word marks), unmodified from the Facthory Design System; the About box draws the mark, never recoloured, stretched, cropped or redrawn. Not in the app icons |
| `facthory/sync.py` | Merges the next upstream release (W3), resolving the two known conflicts below |
| `facthory/README.md` | This list |
| `facthory/.gitignore` | Keeps Python's bytecode out of the repository |
| `.github/README.md` | The repository's front page |
| `.github/workflows/facthory.yml` | The branded build: apply, upstream's gate on the branded tree, release build, mark check. `main` requires its `branded` check, a name we own, beside upstream's `gate / gate (ubuntu-24.04)` and the release workflow's `release` |
| `.github/workflows/upstream-sync.yml` | Every three hours: merge the next upstream release on `sync/<tag>`, open its pull request, merge it once the checks `main` requires pass |
| `.github/workflows/facthory-release.yml` | Releases by an explicit act: a manual run from `main` with `publish`, or a push to `main` only when the repository variable `RELEASE_ON_MERGE` is `true` (off by default), builds, signs, install-checks and publishes `v<version>` when it has no release. Every pull request builds and install-checks unsigned; `main` requires its `release` check |
| `facthory/tag_commit.sh` | The commit a release tag points at, for `facthory-release.yml`; any lookup error stops the run instead of reading as no tag |
| `facthory/signing_preflight.py`, `facthory/test_signing_preflight.py` | Before any build of a signing run, checks that every secret of the environment `release` is set and well formed (names only in the log), with its tests |
| `facthory/release.py` | Collects a release's files and writes `SHA256SUMS`, the update feed `latest.json` (with its rollout) and the notes |
| `facthory/install_check.py` | Installs a release's files on macOS, Windows or Linux as a user would, over the newest release's, and checks versions and signatures |
| `facthory/downloads.sh` | Serves a release's files and the update feed from `downloads.facthory.com` (Cloudflare R2), for the release and rollout workflows; the feed only once every file it names is served |
| `.github/workflows/facthory-rollout.yml` | Halts a release (marks it a pre-release, so the one before is the latest again) or resumes it, by hand |
| `facthory/packages.py` | Builds the apt and dnf repositories from the newest releases' `.deb` and `.rpm` files, signed |
| `.github/workflows/facthory-packages.yml` | Publishes those repositories on GitHub Pages: called by the release, or when a person publishes one |
| `facthory/dmg/background.svg` | The disk image window, from upstream's, in our colours and with our name |
| `facthory/update/facthory_update.rs` | The updater, copied into the app at build time (see Updates) |
| `facthory/ui/facthory_logo.rs` | The About box's logo: the mark on a light theme, the mono mark on a dark one. Not copied into the app since upstream 0.21, whose About box is a dialog of the craft libraries with no place for it; kept for when it has one |
| `facthory/update/updates_ui.rs` | Replaces upstream's update window (`crates/ui-egui/src/updates_ui.rs`): Help's Check for Updates asks our updater, whose notice shows in the window; upstream's updater is left out (see Updates) |
| `facthory/dock/` | macOS: the app stays in the Dock when its last window closes and answers a click there (see The Dock) |
| `.github/workflows/facthory-codeql.yml` | CodeQL for rust, python and actions, by hand only: writes SARIF without uploading it to code scanning and keeps it as the artifact `codeql-sarif` (14 days), so the findings of GitHub's default setup can be read |
| `.github/workflows/facthory-fidelity.yml` | The fidelity corpus run: weekly, by hand, and on corpus changes; pass rates as the job summary |
| `facthory/corpus/` | The fidelity corpus (W6): `corpus.toml` (real Office files, pinned, never committed), `fidelity.py` (the runner), `scan.py` (checks a candidate file), and its README |
| `facthory/store/listing.md` | The Microsoft Store listing (W9): every field ready to paste, with what must happen before it is submitted |
| `facthory/guide/switching.md` | The switching guide (W7): install, open your files, what is the same, what is missing |
| `facthory/launch/` | Launch material for all three apps: the launch and Store checklists, the privacy policy, the age rating, the MSI requirements, the downloads copy |

And two upstream files changed:

| Path | Change | Why |
| ---- | ------ | --- |
| `.github/dependabot.yml` | Removed | Dependency updates reach us with upstream's releases; our own bump PRs would only diverge from upstream's lockfile |
| `ATTRIBUTION.md` | One block under the title (`<!-- facthory:begin … end -->`), written by `facthory/icons/render.py` | Upstream's `cargo xtask assets` needs a row for every image in the repository, ours included; upstream seldom edits the top of the file, and after a merge that touches it, `render.py --attribution` rewrites the block |

## What the brand changes in a build

`facthory/rebrand.py apply` makes these changes, all declared in `brand.toml`:

- **Name**: WordCraft becomes Facthory Page in the interface, every translation, the CLI, the MCP
  server, file metadata the app writes, the installers and the Linux metadata.
- **Identifiers**: `ai.storyteller.wordcraft` becomes `com.facthory.page` (bundle id, desktop id,
  AppStream id, icon names); crates, binaries and folders `wordcraft*` become `facthorypage*`;
  environment variables `WORDCRAFT_*` become `FACTHORY_PAGE_*`; Windows ProgIDs `FacthoryPage.*`.
- **Publisher**: Bandpey GmbH in the Windows file properties, the MSI and the Linux packages.
- **Windows Installer**: the UpgradeCode and every component GUID derive from our namespace, so
  Facthory Page never upgrades, replaces or shares components with an installed WordCraft.
- **Icons**: our own set replaces upstream's (`facthory/icons/app-icon/`). On macOS the bundle's
  icon follows the system's appearance and the app sets no Dock icon of its own (see Icons).
- **Links**: website `facthory.com/page`, source `github.com/FACTHORYAI/page`; the community
  (Discord) buttons become "Help and feedback", open our issue tracker, and the title-bar button
  is off by default.
- **Marks removed**: `docs/brand/` (the ArtCraft name, wordmark and logos) is deleted.
- **Credits kept**: the About box says "Based on WordCraft by the ArtCraft team" and keeps
  upstream's copyright next to ours; `LICENSE-*` and `NOTICE` are never touched; `ATTRIBUTION.md`
  keeps every upstream credit and lists our icon as ours.

Telemetry and crash reporting: WordCraft has none, so there is nothing to turn off. Updates:
WordCraft has its own updater (craft-update), which checks and installs upstream's releases by
upstream's repositories and ids; our builds leave it out, and ours reads the update feed of our
releases (see Updates).

## Releases

The version is upstream's, in `Cargo.toml`. A fix of ours that can't wait for upstream's next
release gets the next patch number in `brand.toml` (`[release]`, today 0.21.1 on 0.21.0): the brand
writes it into the branded `Cargo.toml`, and the release notes say both numbers. Once upstream's
number is higher it counts again. When upstream releases the very number we have taken, or one
below it, the branded build stops and says so: raise ours to the next free number, since tags
can't move and the apps only take a higher version (`facthory/version.py`, `test_version.py`).

A release is an explicit act. Merging to `main` releases nothing by default. A manual run of
`.github/workflows/facthory-release.yml` from `main` with `publish` (`gh workflow run
facthory-release.yml -R FACTHORYAI/<app> --ref main -f publish=true`) is a release when the
version in `Cargo.toml` (normally upstream's release the sync just merged) has no release yet and
is newer than the newest one. A push to `main` counts as that request only when the repository
variable `RELEASE_ON_MERGE` is exactly `true`. It is unset, and the owner's switch: once it is
set (`gh variable set RELEASE_ON_MERGE --repo FACTHORYAI/<app> --body true`), every upstream
release the sync merges publishes by itself. While it is off, a push builds nothing, signs
nothing, says in the log that the version has no release yet and that releasing on merge is off,
and its `release` check passes. `sign` (a manual run from `main`) is the rehearsal: it builds and
signs everything and publishes nothing. Each platform brands a fresh checkout
and runs upstream's packaging scripts, which sign with the secrets of the environment `release`
(`bandpey-hq/github-infra`, which only `main` may use and no person approves):

| Platform | Files | Signing |
| -------- | ----- | ------- |
| macOS | `facthorypage-<v>-macos-universal.dmg`, CLI zip | Developer ID, notarized with an App Store Connect API key, stapled |
| Windows | `facthorypage-<v>-windows-x64.msi` and `-arm64.msi`, portable zips | Authenticode |
| Linux | AppImage (with `.zsync`), `.deb`, `.rpm`, `.tar.gz`; x86_64 and aarch64 | SHA-256 sums |

The macOS disk image never ships a file with a Finder attribute: upstream's script clears the bundle's attributes before signing, builds the image with `hdiutil create -srcfolder` and verifies the app inside the finished image before it is notarized (its #525); a brand rule keeps the staged copy clean too. Grid and Deck, whose upstream still used `hdiutil makehybrid -hfs` (which gives every file a `com.apple.FinderInfo` attribute), get the same steps from `facthory/dmg/image.sh`.

In a run that signs, a `preflight` job first checks every secret of the environment (`facthory/signing_preflight.py`: the certificate opens and names Bandpey GmbH's team, the API key parses, the Azure values name the signing account) and every build waits for it.

Then `facthory/install_check.py` installs each platform's files on a machine of that platform,
as a user would: the DMG's app and the CLI on macOS; the MSI for each architecture on Windows,
over the newest release's MSI, which it must upgrade into one installed copy, then uninstalled;
the AppImage, and the `.deb` and `.rpm` (over the newest release's) on Linux. Each program must
report the new version, and the signatures of a run that signs (a release, or the `sign` rehearsal) must hold (Developer ID and notarization on
macOS, Authenticode by Bandpey GmbH on Windows). Only when every platform passes does the run
publish the GitHub release `v<version>`, which also creates the tag, with `SHA256SUMS` and
`latest.json`, then call `facthory-packages.yml`. `facthory/downloads.sh` then serves the
published files from `https://downloads.facthory.com/releases/page/<v>/` and, last, the feed. A version older than the newest release, or one
that is not `major.minor.patch`, is never released.

bandpey-hq/github-infra's `release-tags` ruleset stops anyone, this workflow included, from
moving or deleting a `v*` tag, but anyone with write access can push one, and GitHub ignores a
release's target when its tag exists. So the run refuses a `v<version>` tag on another commit
before it builds, before the draft and just before publishing, and checks the tag once published
(`facthory/tag_commit.sh`, which stops on any lookup error). A run that fails before publishing
can be re-run. When something fails after publishing, re-run the failed jobs: the publish step
finds the release published and only checks its tag, then `facthory-packages.yml` runs (it can
also be run by hand). A published release and its tag can't change: a broken one is halted
(`facthory-rollout.yml`) and replaced by a new version.

Every pull request builds and install-checks everything unsigned, as does a manual run, which
signs on `main` when asked (`sign`); both keep the files as workflow artifacts. `main` requires
the run's `release` check, which passes only when every build, install check and the publish step
did, or when the run builds nothing (a push that releases nothing), so a change that breaks a
platform's build or install can't merge.

`latest.json`, at `https://downloads.facthory.com/feeds/page/latest.json`, is the update feed: the
version, when it was published, the rollout and, per platform, the file the app updates itself
from on the same host, with its size and SHA-256. The host's files can't change once written; the
feed is the latest release's, cached for a minute. A release reaches every
copy at its next check: the rollout is the schedule `[[0, 100]]` (`STAGED` in `release.py`), all of
them from the first hour. The apps also follow a schedule in steps, such as 10% of copies at first,
25% after a day, 50% after two and all after three, for when there are enough copies for a first
step to tell something; it is written once, since a release can't change after it is published, and
the apps work out the share from the release's age. `facthory-rollout.yml` stops a release by hand
(`halt` marks the release a pre-release, so the release before it is the latest again and the
feed is its, which offers no update; copies that took it keep it) and `resume` restores it.
`serve` uploads a published release to the host again when the release run's upload failed. The `.deb` and `.rpm`
repositories carry the new version at once, since the system's package manager updates those.

Publishing a release also runs `.github/workflows/facthory-packages.yml`: the `.deb` and `.rpm`
files of the two newest releases become a signed apt repository and a dnf repository on this
repository's GitHub Pages site, `https://facthoryai.github.io/page/`, whose front page says how
to add them. Installs from there update with the system.

## Updates

`facthory/update/facthory_update.rs` is copied into the app when the brand is applied, and
`main.rs` calls it (`brand.toml`): start, the check a person asks for, the notice in the window in
use, the install while no window is open, and the install as the app quits. At start and once a day
while the app runs (after an hour when the read failed) it reads `latest.json`. When that names a
newer version that has reached this copy (each copy draws a lasting bucket, 0 to 99, kept as
`bucket` in `update.json`, and takes the update once the feed's rollout exceeds it), it downloads
this platform's file in the background and checks its size and SHA-256 against the feed. On macOS
and Windows it also checks that the system accepts the file's signature and that the signer is
the one who signed the running app. A notice then says the update installs when the app quits,
with "Restart to update". When a release is halted after a copy downloaded it, the copy drops it at
its next read.

Help ▸ Check for Updates does the same there and then, for a release at any step (but not for a
halted one, whose share is none) and for a version that was skipped, and the notice says how it
goes: checking, up to date, downloading, ready, or why it failed. The notice speaks English and
German, its words in `facthory_update.rs`: the interface catalogs are upstream's.

On macOS the app stays in the Dock when its last window closes (see the Dock below), so a ready
update also installs once no window has been open for a minute: no document is open then. The app
starts again without a window and without coming to the front (`--without-window`). It tries that
once a version, noted as `unattended` in `update.json`; after a failure the version still installs
when the app quits.

Whether this copy can take the update's place is looked at before the download: a copy in a
read-only folder, or without a signature, only gets the notice with the link. A version
that arrived whole and did not install is downloaded again a day later at the earliest, across
restarts (`tried` in `update.json`): such a copy says so instead of downloading it at every start.
A download that broke off starts again at the next check. Check for Updates tries at once.

A file double-clicked in the second in which the app ends to install an update can go unanswered:
macOS hands it to the process that is ending. A second double-click opens it. The app cannot see
such a file any more, and only updates by itself after a minute without a window.

| Copy | How it updates |
| ---- | -------------- |
| macOS app in a writable folder | The new bundle takes the old one's place after the app quits |
| Windows, installed with the MSI | The MSI upgrades it after the app quits: a copy for the current account (the installer's default) without asking, one for everyone with the administrator prompt |
| Linux AppImage in a writable folder | The new AppImage takes the old one's name |
| `.deb`, `.rpm` | The system's updates, from our repositories; the notice says so |
| Portable zips, tarballs, unsigned builds | A notice with a link to the release |

Downloads use the system's `curl`, so the app carries no TLS stack. Only builds made by the
release workflow (`FACTHORY_UPDATE_FEED`) check. Updates are off in runs without preferences,
with `FACTHORY_UPDATES=off` in the environment, or with `{"enabled": false}` in `update.json` in
the settings folder, which leaves Check for Updates; "Skip this version" is kept there too.

## The Dock (macOS)

The red button closes the window, asking about unsaved changes, and the app stays in the Dock, as
Mac document apps do. A click on its icon opens the Start screen, or brings back a minimized
window. Cmd+Q quits. On Windows and Linux the last window's close still quits the app.

Upstream quits with its last window and has no answer to the click, an Apple event (`rapp`,
"reopen") that its windowing library doesn't handle. `facthory/dock/crate` is a small crate that
does; it stands apart because it needs `unsafe` to register the handler, which the workspace
forbids everywhere else. `facthory/dock/last_window.rs` is what the app does without a window. A
document opened from the Finder, or a command chosen in the menu bar, opens a window as well.
`cargo test -p facthory-dock` sends the app's process a real click without a window on the screen;
`last_window_tests.rs` goes through the close, the click and the quit in the interface's headless
harness.

Text still being typed in a field is written into the document before a close or a quit asks. The
close belongs to the document the button was pressed for: a document opened meanwhile keeps its
window and its work. A quit asks again about a document that was edited while it asked about
another.

Quitting always ends. A print job that is still being sent holds it for 15 seconds, then the app
asks whether to quit anyway. As the app leaves, a downloaded update is handed over first, then the
recovery copies and the print job have a few seconds each, and a watch ends the process after ten.
A recovery copy is only deleted for a document that was saved or answered for.

## The check

`facthory/rebrand.py check [built files]` fails when an upstream mark (ArtCraft, WordCraft, the
sibling apps, upstream's domains and publisher) is left in the shipped text (`packaging/`,
`assets/`, build scripts) or in the built binaries, outside the credits `brand.toml` allows.
The branded build runs it on the release binaries.

## Carried sources

Upstream builds against git dependencies of its own organisation (craft-libs, and in some apps
craft-ai-integrations or vectorcraft), whose source would otherwise never pass through the brand and
whose strings (help texts, format identifiers, the other apps' names, panic locations) would reach
our binaries under upstream's names. `third_party/<repository>/source.tar.xz` carries each one **unmodified**
(one deterministic archive, so thousands of upstream's files do not sit in front of every tool that reads
the repository), at the revision `Cargo.lock` pins, with its `REVISION`, licence and notice files beside
it; `rebrand.py` unpacks it into `src/` and builds against it (`[[vendor]]` in `brand.toml`):
the `[patch]` entries that name the repository's git address point into the copy, and the same
tokens and rules brand it like the rest of the tree. The copy is the crates a build uses and the crates
those name as dependencies of any kind (cargo loads their manifests with the repository's
workspace), plus the repository's root files and its `licenses/` (licences, NOTICE, ATTRIBUTION.md).
Every crate in them is MIT OR Apache-2.0 (the vendored libraries inside keep their own notices);
ATTRIBUTION.md's Facthory block lists each copy with its revision.

- `python3 facthory/vendor_libs.py` brings every copy to the revision `Cargo.lock` pins;
  `--check` fails when one is not at it. `facthory/sync.py merge` runs it after a merge and commits
  the result apart from the merge (`python3 facthory/test_vendor_libs.py` tests both).
- `rebrand.py apply` checks the copies first (the revision is `Cargo.lock`'s, the archive is what its
  `MEMBERS` says) and stops otherwise. `--check` does the same, and compares the archive to a fresh build
  when a checkout is at hand; `--from NAME=DIR` names the checkout of each repository. An archive whose
  members are unchanged is never rewritten (liblzma differs between machines).
- Upstream-owned files Facthory changes, where a sync conflict is therefore expected: the
  `nightly-source-contract` job's `if:` in `.github/workflows/packaging-lint.yml`. On such a conflict keep upstream's side and apply the change again.
- Nothing in `third_party/` is edited. A mark in it is a token or a rule in `brand.toml`; tokens
  keep working across revisions, a rule that no longer matches fails the build (`optional = true`
  for the ones about text upstream may drop). A token with `code` takes that form in Rust code where
  the word is not inside a string ("Facthory Page" in a string, `FacthoryPage` as a name).
- Data checkouts (craft-fonts, craft-i18n) are fonts and language tables; the strings of craft-i18n
  that ship are branded through `[i18n]`.

## Upstream sync

`.github/workflows/upstream-sync.yml` runs as the GitHub App **facthory-office-sync**
(bandpey-hq/github-infra, `apps/office-sync.json`), because upstream's releases change its own
workflows and the Actions token may not push those. Its key is a secret of the environment
`upstream-sync`, which only `main` may use; until the App exists, the workflow does nothing.

1. Every three hours, `facthory/sync.py merge` takes the oldest upstream release `main` lacks
   and merges it on `sync/<tag>`. A change upstream made to a file we removed keeps it removed;
   a conflict in `ATTRIBUTION.md` takes upstream's file and writes our block again. Any other
   conflict opens an issue and stops there.
2. The App opens the pull request; the checks run on it as on any other.
3. When the Facthory Page build, its release run or upstream's CI passes on exactly that commit,
   the workflow merges it, through GitHub's auto-merge while other checks still run. When one
   fails, it says so on the pull request: often a rule in `brand.toml` that upstream's change no
   longer matches. Fix it on the branch; the merge follows the green checks.

One sync pull request is open at a time, so releases land in order.

## When upstream changes

Every rule in `brand.toml` states how many matches it expects. When upstream moves or rewords a
string the brand edits, `apply` fails and names the rule; adjust the rule, not upstream's file.
New upstream text that names WordCraft is rebranded by the tokens without a change here; new
marks the tokens miss fail the check.

## Icons

```sh
cargo install resvg
python3 facthory/icons/fit.py --product page   # places the glyph: page-macos.svg, page-flat.svg, page-layer.svg
python3 facthory/icons/render.py                # renders app-icon/ (incl. facthorypage.icon), credits it
python3 facthory/icons/proof.py --product page  # the contact sheet (needs Pillow and origin/main)
python3 facthory/icons/proof.py --product page --appearances   # the macOS 26 appearances (needs Pillow)
```

The glyph (`page.svg`) is with icons' `notepad-text` in its Chrome style, recoloured; it is drawn small in
its own canvas, so an icon made of the file as it is looks small in the Dock. `fit.py` measures it and
scales it, nothing else: on macOS a tile on Apple's grid (824 of 1024, tinted from the glyph's colour)
holds the glyph's box at 72 to 78% of its width (never above 82% of its height); on Windows and Linux
the free-form glyph's longer side is 88% of the canvas, its cut-outs transparent. Facthory's mark is
not in the icon: the About box draws it, `mark.svg`'s render on a light theme and `mark-mono.svg`'s on
a dark one.

### macOS: light, dark, tinted, clear

Owner's decision (2026-11-14): the icon follows the system's theme with a background that suits it, and the
glyph is never redrawn or recoloured. Which macOS shows what:

| System | Reads | Shows |
| ------ | ----- | ----- |
| macOS 26 and later | `CFBundleIconName` → `Assets.car` (an Icon Composer bundle compiled by `actool`) | the light tile or the dark one by the system's appearance; the tinted and clear styles, made by the system from the layer |
| macOS 11 to 15 | `CFBundleIconFile` → `Contents/Resources/<name>.icns` | one icon, the light tile, always: those systems have no per-appearance app icons, so a white tile in a dark Dock cannot be fixed there by any file |

What ships: `facthory/icons/app-icon/facthorypage.icon/` (written by `render.py`: `icon.json` with the light fill, the
dark fill and one layer whose glyph has an image per appearance, `Assets/facthorypage-layer-light.png` (the glyph in the darker variation of its colours, for the white tile) and `Assets/facthorypage-layer-dark.png` (the glyph as it is, pale, for the dark tile), each the glyph alone on a transparent canvas; the layer names them only in `image-name-specializations`, with no `image-name`, because Xcode 27.3's `ictool` and `actool` ignore the specializations when it is there) is copied to
`assets/app-icon/` with the rest of the set. `packaging/macos/package.sh` calls `facthory/appicon.py build` (a rule
in `brand.toml`) after the bundle's files are in place and before it is signed: it selects Xcode 26.0.1 (the
`macos-15` image has it beside its default 16.4), runs `actool` as Tauri's bundler does with
`--enable-icon-stack-fallback-generation=disabled`, checks `assetutil --info` for the icon's image stack in the default
and the dark appearance (`IconImageStack`, named `Unknown` by a macOS 15 host's `assetutil`; tinted and clear are
listed and not required, since the system makes them), copies `Assets.car` into `Contents/Resources/`, sets
`CFBundleIconName` (never `CFBundleIconFile`: the `.icns` stays) and fails the build when a variant, the car, the name
or the fallback is missing. The flag is needed on that host: without it Xcode 26's `actool` crashes on macOS 15 while it
renders the old-format bitmaps (the tool closed the connection). With it Xcode 26.0.1 warns `Failed to generate
flattened icon stack` (expected) and writes the stack alone, with no old-format bitmaps in the car, so systems before
26 show the `.icns`. Xcode 26.1 and later write the bitmaps regardless, as measured on a macOS 26 host (the logged count says); the guard never asks
for them. An earlier guard asked for those bitmaps (`Icon Image` entries) and failed a car that held the whole icon
(release run 43604567145). The release's macOS job runs `appicon.py stub` first, the same build into a throwaway
bundle, so a broken icon fails in the first minutes. `Assets.car` is a resource, so the bundle's signature and
notarization cover it. `install_check.py` runs the same checks on the installed app.

The app sets no Dock icon of its own on macOS (a rule in `brand.toml` on `app_icon()`): eframe's runtime
`setApplicationIconImage` would show one fixed image while the app runs and hide the bundle's.

The dark tile's colours come from the light tile's hue (`fit.py`, `tile_colours`), the same formula for every
app; `render.py` writes both fills into `icon.json` and `proof.py --appearances` composes the proof from that file.
The tinted and clear rows of the proof are simulations (the glyph's luma on a tinted or grey tile): they show that
the glyph's light and dark survive when the colour is taken out, not what macOS draws.

### Windows and Linux

One icon each, as before: Windows has no per-theme app icon (the taskbar and Start show the `.ico`, on light and
dark alike), and the glyph's own dark outline and light body stay legible on both grounds (the first proof sheet's
two grounds). Linux desktops take `Icon=com.facthory.page` from the hicolor theme, whose directories carry one icon
per size; the specification has no light/dark variant of an app icon (a `-symbolic` icon is a redrawn, recoloured
glyph, which is refused), so the free-form glyph with transparent cut-outs stays.
