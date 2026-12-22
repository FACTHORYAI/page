//! Facthory's updater: part of the Facthory patch set (`facthory/update/`), not of upstream.
//! `facthory/rebrand.py` copies it into the app and calls it from `main.rs` (`brand.toml`).
//!
//! At start and once a day while the app runs it reads the update feed of our releases
//! (`latest.json`, which `facthory/release.py` writes and our download host serves); a read that
//! failed is tried again within the hour. Help ▸ Check for Updates reads it there and then and
//! shows how the check goes ([`notice`]). When the feed names a newer version for this copy, it
//! downloads this platform's file in the background and checks its size and SHA-256 against the
//! feed and, on macOS and Windows, that the system accepts its signature and that the same
//! developer signed it as this app. The new version then installs when the app quits; "Restart to
//! update" quits and opens it. On macOS, where the app stays in the Dock without a window, it also
//! installs once no window has been open for a minute, and the app starts again without one
//! ([`idle`]):
//!
//! - macOS: the new app bundle replaces this one, when its folder is writable.
//! - Windows: the MSI upgrades the app it installed, for the current account (its default,
//!   under `%LOCALAPPDATA%\Programs`) or for everyone (under Program Files).
//! - Linux: the new AppImage replaces this one (`$APPIMAGE`), when its folder is writable.
//!
//! Whether this copy can take the update's place is looked at before the download, and a version is
//! that arrived whole and did not install is downloaded again a day later at the earliest, across
//! restarts (`tried` in `update.json`): such a copy says so instead of downloading it at every
//! start. A download that broke off starts again at the next check. Check for Updates tries at once.
//!
//! Which copies a release reaches is the feed's to say: its `rollout` is a share of copies, or
//! shares by hours since `published`, against this copy's own lasting bucket, 0 to 99. A release
//! is offered to every copy at once today (`release.py`). Check for Updates takes a release at any
//! share but none: a share of 0 is a halted release. A
//! version that is downloaded and then halted is dropped at the next read.
//!
//! A .deb or .rpm install gets a notice that the system's updates install the new version (from
//! our apt and dnf repositories, `facthory/packages.py`); any other copy (the portable zips and
//! tarballs, a read-only folder, an unsigned build) gets a notice with a link to the release. Builds
//! without `FACTHORY_UPDATE_FEED` (every build but our release workflow's) never check, nor do runs
//! without preferences or with `FACTHORY_UPDATES=off`; with `"enabled": false` in `update.json` in
//! the settings folder, only Check for Updates does.
//!
//! Downloads go through the system's `curl`, which macOS, Windows 10 and later, and Linux
//! desktops ship, so the app carries no TLS stack of its own; SHA-256 is here too, so the module
//! needs no dependency beyond egui, serde_json and log, which every app has. Its words are here as
//! well, in English and German: the interface catalogs are upstream's.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The update feed, set by the release workflow; builds without it never check.
const FEED: Option<&str> = option_env!("FACTHORY_UPDATE_FEED");
/// The releases' page, for a copy that can't check.
const RELEASES: &str = "https://github.com/FACTHORYAI/page/releases/latest";
/// This build's version, which the feed's must exceed.
const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Seconds between two reads of the feed while the app runs.
const INTERVAL: u64 = 24 * 60 * 60;
/// Seconds to the next read after one that failed (no network yet at start, say).
const RETRY: u64 = 60 * 60;
/// How often the wait for the next read looks at the clock: a wait stands still while the
/// computer sleeps, the clock does not.
const TICK: Duration = Duration::from_secs(5 * 60);
/// How long no window has to be open before a ready update installs by itself, so that closing one
/// window and opening the next is not interrupted.
const UNATTENDED: Duration = Duration::from_secs(60);
/// The launch argument of the start after such an install: no window opens.
pub const WITHOUT_WINDOW: &str = "--without-window";
/// The largest feed and file read; the feed states each file's size, which is checked.
const FEED_MAX: u64 = 64 * 1024;
const FILE_MAX: u64 = 2 * 1024 * 1024 * 1024;

/// How long the process may take to end once it leaves ([`end_within`]).
#[cfg_attr(test, allow(dead_code))] // the tests' process goes on
pub const END_LIMIT: Duration = Duration::from_secs(10);

/// How the last check went.
#[derive(Clone, Debug, PartialEq)]
enum Phase {
    Idle,
    Checking,
    UpToDate,
    Downloading {
        version: String,
    },
    /// A newer version this copy can't install itself: the notice links to its release.
    /// `packaged`: the system's package manager updates this copy (a .deb or .rpm install).
    Available {
        version: String,
        page: String,
        packaged: bool,
    },
    Failed(Why),
}

/// Downloaded and checked: installs when the app quits.
#[derive(Clone, Debug, PartialEq)]
struct Ready {
    version: String,
    install: Install,
}

/// Why a check or a download did not work, as the notice says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Why {
    /// This build or run never checks.
    Off,
    /// No answer from the server, or the transfer broke off.
    Connection,
    /// The server's answer makes no sense.
    Feed,
    /// The file is not the one the feed describes.
    Damaged,
    /// The file could not be written.
    Disk,
}

/// A failed step: what the notice says and what the log keeps.
#[derive(Debug)]
struct Failure {
    why: Why,
    detail: String,
}

#[derive(Clone, Debug, PartialEq)]
enum Install {
    /// Put the app bundle `staged` in the place of `bundle` (macOS).
    Bundle { staged: PathBuf, bundle: PathBuf },
    /// Run the MSI, which upgrades the installed app `exe` (Windows); `machine`: installed for
    /// everyone, not only for the current account.
    Msi { msi: PathBuf, exe: PathBuf, machine: bool },
    /// Put the AppImage `staged` in the place of `target` (Linux).
    AppImage { staged: PathBuf, target: PathBuf },
}

/// How this copy of the app can update itself, if it can.
#[derive(Clone, Debug, PartialEq)]
enum Method {
    Bundle(PathBuf),
    Msi { exe: PathBuf, machine: bool },
    AppImage(PathBuf),
}

/// Whether the app opens again once the update is installed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Restart {
    /// It was quit.
    No,
    /// "Restart to update".
    Yes,
    /// It ran without a window and goes on so.
    WithoutWindow,
}

struct Shared {
    name: &'static str,
    /// `None` for a run without preferences, which never checks.
    settings: Option<PathBuf>,
    /// The window's context, from the first frame: the check repaints it when something changed.
    ctx: Option<egui::Context>,
    phase: Phase,
    ready: Option<Ready>,
    /// The person asked for the check: its progress and a failure show too.
    asked: bool,
    /// The check asked for is still to be made.
    due: bool,
    /// The thread that checks runs.
    running: bool,
    /// The notice was closed.
    hidden: bool,
    restart: Restart,
    /// Since when no window has been open.
    unattended: Option<Instant>,
}

static SHARED: OnceLock<Mutex<Shared>> = OnceLock::new();
/// Wakes the thread that checks when the person asks for a check.
static ASKED: Condvar = Condvar::new();
/// Set by `disable`: this process never checks for or installs an update.
static DISABLED: AtomicBool = AtomicBool::new(false);

fn shared() -> Option<MutexGuard<'static, Shared>> {
    SHARED.get().map(|m| m.lock().unwrap_or_else(PoisonError::into_inner))
}

/// Changes the shared state and shows it.
fn change(f: impl FnOnce(&mut Shared)) {
    let Some(mut s) = shared() else { return };
    f(&mut s);
    if let Some(ctx) = &s.ctx {
        ctx.request_repaint();
    }
}

/// Starts the checks, unless this build or run doesn't update (see the module docs).
/// `name` is the app's name; `settings` its settings folder, `None` for a run without preferences.
pub fn start(name: &'static str, settings: Option<PathBuf>) {
    let automatic = settings.as_deref().is_some_and(|s| Saved::load(s).enabled);
    let state = Shared {
        name,
        settings,
        ctx: None,
        phase: Phase::Idle,
        ready: None,
        asked: false,
        due: false,
        running: false,
        hidden: false,
        restart: Restart::No,
        unattended: None,
    };
    if SHARED.set(Mutex::new(state)).is_err() {
        return;
    }
    if !automatic {
        log::info!("updates: no checks but the ones asked for");
        return;
    }
    if let Some(mut s) = shared() {
        spawn(&mut s, true);
    }
}

/// Starts the thread that checks, where this build and run may; whether it runs.
fn spawn(s: &mut Shared, automatic: bool) -> bool {
    if s.running {
        return true;
    }
    let off = DISABLED.load(Ordering::Relaxed) || std::env::var("FACTHORY_UPDATES").is_ok_and(|v| v.eq_ignore_ascii_case("off"));
    let (Some(feed), Some(settings), false) = (FEED, s.settings.clone(), off) else {
        log::info!("updates: off in this build or run");
        return false;
    };
    let name = s.name;
    match std::thread::Builder::new().name("updates".into()).spawn(move || run(name, feed, &settings, automatic)) {
        Ok(_) => s.running = true,
        Err(e) => log::warn!("updates: {e}"),
    }
    s.running
}

/// Help ▸ Check for Updates: reads the feed now and shows how it goes.
pub fn check_now() {
    change(|s| {
        s.asked = true;
        s.hidden = false;
        s.due = spawn(s, false);
        if !s.due {
            s.phase = Phase::Failed(Why::Off);
        } else if !matches!(s.phase, Phase::Downloading { .. }) {
            s.phase = Phase::Checking;
        }
    });
    ASKED.notify_all();
}

/// Shows the notice of the update, when there is one, in the window being drawn; call it each
/// frame for the window in use. `quitting`: the app is asking about unsaved documents or quits.
/// True when the person chose "Restart to update": the app quits, asking about unsaved documents
/// as it always does, and [`on_exit`] installs.
pub fn notice(ctx: &egui::Context, german: bool, quitting: bool) -> bool {
    let Some(mut s) = shared() else { return false };
    if s.ctx.is_none() {
        s.ctx = Some(ctx.clone());
    }
    if !quitting {
        // A restart that was cancelled at the question about unsaved documents is off.
        s.restart = Restart::No;
    }
    let Some(shows) = View::of(&s) else { return false };
    let Some(action) = shows.draw(ctx, &Words::new(s.name, german)) else { return false };
    match action {
        Action::Hide => {
            s.hidden = true;
            s.asked = false;
        }
        Action::Restart => {
            s.restart = Restart::Yes;
            return true;
        }
        Action::Open(url) => {
            s.hidden = true;
            open_link(&url);
        }
        Action::Skip(version) => {
            s.hidden = true;
            if let Some(settings) = &s.settings {
                Saved::update(settings, |saved| saved.skip = Some(version));
            }
        }
        Action::Again => {
            drop(s);
            check_now();
        }
    }
    false
}

/// Whether a ready update installs now because no window is open (macOS): the app then quits, and
/// starts again without a window. Call it each frame of the app's logic; `no_window` says that no
/// window, and so no document, is open.
#[allow(clippy::disallowed_methods)] // the desktop app (native only): wasm never runs it
pub fn idle(ctx: &egui::Context, no_window: bool) -> bool {
    let Some(mut s) = shared() else { return false };
    if s.ctx.is_none() {
        s.ctx = Some(ctx.clone());
    }
    if !no_window {
        s.unattended = None;
        return false;
    }
    let open_for = s.unattended.get_or_insert_with(Instant::now).elapsed();
    let Some(ready) = &s.ready else { return false };
    if let Some(wait) = UNATTENDED.checked_sub(open_for).filter(|w| !w.is_zero()) {
        ctx.request_repaint_after(wait);
        return false;
    }
    let (version, settings) = (ready.version.clone(), s.settings.clone());
    if let Some(settings) = settings {
        // One attempt a version: an install that does not take must not start the app over and over.
        // It still installs when the app is quit.
        if Saved::load(&settings).unattended.as_ref() == Some(&version) {
            return false;
        }
        Saved::update(&settings, |saved| saved.unattended = Some(version));
    }
    s.restart = Restart::WithoutWindow;
    true
}

/// Whether this process was started without a window, by the update [`idle`] installed.
pub fn starts_without_window() -> bool {
    cfg!(target_os = "macos") && std::env::args_os().skip(1).any(|a| a == WITHOUT_WINDOW)
}

/// Turns the updater off for the rest of this process: nothing is checked, offered or installed.
/// For a process that still carries another program's AppImage variables, which an install would
/// take for this copy's file and replace (upstream #5653). Call it before `start`.
#[allow(dead_code)] // for the apps that ship as an AppImage with a launcher of their own
pub fn disable() {
    DISABLED.store(true, Ordering::Relaxed);
}

/// Ends the process if it has not ended by itself `limit` from now. Call it first as the app
/// leaves: a worker or a printer that does not answer must not keep an app without a window in the
/// Dock, nor hold the update that waits for its end. What the app saves is written before that, or
/// by renaming a finished file, so nothing is left half done.
pub fn end_within(limit: Duration) {
    let watch = move || {
        std::thread::sleep(limit);
        log::error!("the app did not end within {} s: ending it", limit.as_secs());
        // `exit` runs what the system's libraries registered for the end, which may wait as well.
        let _ = std::thread::Builder::new().spawn(|| {
            std::thread::sleep(Duration::from_secs(2));
            std::process::abort();
        });
        std::process::exit(0);
    };
    if let Err(e) = std::thread::Builder::new().name("exit-watch".into()).spawn(watch) {
        log::warn!("no watch over the exit: {e}");
    }
}

/// Runs `wait` on a thread of its own and waits for it `limit` at most; whether it ended.
#[allow(dead_code)] // for the apps that wait for a print job as they leave
pub fn wait_at_most(limit: Duration, wait: impl FnOnce() + Send + 'static) -> bool {
    let (done, ended) = std::sync::mpsc::channel();
    let run = move || {
        wait();
        let _ = done.send(());
    };
    std::thread::Builder::new().name("exit-wait".into()).spawn(run).is_ok() && ended.recv_timeout(limit).is_ok()
}

/// Hands a downloaded update, if there is one, to a process that installs it once this one has
/// ended; call as the app quits, before anything that waits.
pub fn on_exit() {
    if DISABLED.load(Ordering::Relaxed) {
        return;
    }
    let Some(mut s) = shared() else { return };
    let Some(Ready { version, install }) = s.ready.take() else { return };
    match finish(&install, s.restart) {
        Ok(()) => log::info!("updates: installing {} {version}", s.name),
        Err(e) => log::warn!("updates: {e}"),
    }
}

// ---------------------------------------------------------------------------------------------
// The notice.

/// What the notice shows.
#[derive(Clone, Debug, PartialEq)]
enum View {
    Checking,
    UpToDate,
    Downloading(String),
    Ready(String),
    Available { version: String, page: String, packaged: bool },
    Failed(Why),
}

#[derive(Debug, PartialEq)]
enum Action {
    Hide,
    Restart,
    Open(String),
    Skip(String),
    Again,
}

impl View {
    /// A check nobody asked for shows only what it found.
    fn of(s: &Shared) -> Option<View> {
        if s.hidden {
            return None;
        }
        let ready = s.ready.as_ref().map(|r| View::Ready(r.version.clone()));
        match &s.phase {
            Phase::Checking if s.asked => Some(View::Checking),
            Phase::Downloading { version } if s.asked => Some(View::Downloading(version.clone())),
            Phase::Failed(why) if s.asked => Some(View::Failed(*why)),
            Phase::UpToDate if s.asked && ready.is_none() => Some(View::UpToDate),
            Phase::Available { version, page, packaged } => {
                Some(View::Available { version: version.clone(), page: page.clone(), packaged: *packaged })
            }
            _ => ready,
        }
    }

    /// The headline, the line under it, and the buttons.
    fn content(self, w: &Words) -> (String, String, Vec<(&'static str, Action)>) {
        let close = (w.close, Action::Hide);
        match self {
            View::Checking => (w.checking.into(), String::new(), vec![]),
            View::UpToDate => (w.up_to_date(), w.newest(), vec![close]),
            View::Downloading(version) => (w.downloading(&version), w.go_on.into(), vec![close]),
            View::Ready(version) => (w.ready(&version), w.installs_at_quit(), vec![(w.restart, Action::Restart), (w.later, Action::Hide)]),
            View::Available { version, page, packaged } => (
                w.available(&version),
                if packaged { w.by_the_system } else { w.by_hand }.into(),
                vec![(if packaged { w.whats_new } else { w.download }, Action::Open(page)), (w.skip, Action::Skip(version)), (w.later, Action::Hide)],
            ),
            View::Failed(why) => {
                let page = (w.releases, Action::Open(RELEASES.into()));
                let buttons = if why == Why::Off { vec![page, close] } else { vec![(w.again, Action::Again), page, close] };
                (w.failed.into(), w.why(why).into(), buttons)
            }
        }
    }

    fn draw(self, ctx: &egui::Context, words: &Words) -> Option<Action> {
        let (title, text, buttons) = self.content(words);
        let mut action = None;
        egui::Window::new("updates")
            .id(egui::Id::unique("facthory-update").with(ctx.viewport_id()))
            .title_bar(false)
            .resizable(false)
            .collapsible(false)
            .anchor(egui::Align2::RIGHT_BOTTOM, [-16.0, -48.0])
            .show(ctx, |ui| {
                ui.set_max_width(340.0);
                ui.label(egui::RichText::new(title).strong());
                if !text.is_empty() {
                    ui.label(text);
                }
                ui.horizontal_wrapped(|ui| {
                    for (label, does) in buttons {
                        if ui.button(label).clicked() {
                            action = Some(does);
                        }
                    }
                });
            });
        action
    }
}

/// The notice's words in one language.
struct Words {
    name: &'static str,
    german: bool,
    checking: &'static str,
    go_on: &'static str,
    by_the_system: &'static str,
    by_hand: &'static str,
    failed: &'static str,
    restart: &'static str,
    later: &'static str,
    skip: &'static str,
    download: &'static str,
    whats_new: &'static str,
    releases: &'static str,
    again: &'static str,
    close: &'static str,
}

impl Words {
    fn new(name: &'static str, german: bool) -> Words {
        if german {
            Words {
                name,
                german,
                checking: "Es wird nach Updates gesucht …",
                go_on: "Sie können weiterarbeiten.",
                by_the_system: "Die Softwareaktualisierung Ihres Systems installiert die neue Version.",
                by_hand: "Laden Sie die neue Version von ihrer Seite herunter.",
                failed: "Das Update hat nicht geklappt",
                restart: "Neu starten und aktualisieren",
                later: "Später",
                skip: "Diese Version überspringen",
                download: "Herunterladen",
                whats_new: "Neuerungen",
                releases: "Zur Downloadseite",
                again: "Erneut versuchen",
                close: "Schließen",
            }
        } else {
            Words {
                name,
                german,
                checking: "Checking for updates…",
                go_on: "You can go on working.",
                by_the_system: "Your system's software updates install it.",
                by_hand: "Download it from its release page.",
                failed: "The update did not work",
                restart: "Restart to update",
                later: "Later",
                skip: "Skip this version",
                download: "Download",
                whats_new: "What's new",
                releases: "Open the download page",
                again: "Try again",
                close: "Close",
            }
        }
    }

    fn up_to_date(&self) -> String {
        let name = self.name;
        if self.german { format!("{name} ist auf dem neuesten Stand") } else { format!("{name} is up to date") }
    }

    fn newest(&self) -> String {
        if self.german { format!("{VERSION} ist die neueste Version.") } else { format!("{VERSION} is the newest version.") }
    }

    fn downloading(&self, version: &str) -> String {
        let name = self.name;
        if self.german { format!("{name} {version} wird heruntergeladen …") } else { format!("Downloading {name} {version}…") }
    }

    fn ready(&self, version: &str) -> String {
        let name = self.name;
        if self.german { format!("{name} {version} ist bereit") } else { format!("{name} {version} is ready") }
    }

    fn installs_at_quit(&self) -> String {
        let name = self.name;
        if self.german {
            format!("Die neue Version wird installiert, wenn Sie {name} beenden.")
        } else {
            format!("It installs when you quit {name}.")
        }
    }

    fn available(&self, version: &str) -> String {
        let name = self.name;
        if self.german { format!("{name} {version} ist verfügbar") } else { format!("{name} {version} is available") }
    }

    fn why(&self, why: Why) -> &'static str {
        match (why, self.german) {
            (Why::Off, false) => "This copy does not update itself.",
            (Why::Off, true) => "Diese Kopie aktualisiert sich nicht selbst.",
            (Why::Connection, false) => "The update server could not be reached, or the connection broke off. Check your internet connection.",
            (Why::Connection, true) => "Der Updateserver war nicht erreichbar, oder die Verbindung brach ab. Prüfen Sie Ihre Internetverbindung.",
            (Why::Feed, false) => "The update server gave an answer that could not be read.",
            (Why::Feed, true) => "Die Antwort des Updateservers war nicht lesbar.",
            (Why::Damaged, false) => "The downloaded file is not the one that was released, so it was not installed.",
            (Why::Damaged, true) => "Die geladene Datei ist nicht die veröffentlichte und wurde deshalb nicht installiert.",
            (Why::Disk, false) => "The new version could not be saved. Check the free space on your disk.",
            (Why::Disk, true) => "Die neue Version konnte nicht gespeichert werden. Prüfen Sie den freien Speicherplatz.",
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The check, on its own thread.

fn run(name: &str, feed: &str, settings: &Path, automatic: bool) {
    let downloads = settings.join("updates");
    // What an earlier run downloaded or staged: installed by now, or abandoned.
    let _ = std::fs::remove_dir_all(&downloads);
    match Method::for_this_copy(name) {
        Some(Method::Bundle(bundle)) => remove_any(&staged_beside(&bundle)),
        Some(Method::AppImage(target)) => remove_any(&staged_beside(&target)),
        _ => {}
    }
    let mut last: Option<Checked> = None;
    loop {
        let asked = wait_for_check(automatic, last);
        let checked = check(name, feed, settings, &downloads, asked);
        last = Some(Checked { at: now(), failed: checked.is_err() });
        if let Err(e) = checked {
            log::warn!("updates: {}", e.detail);
            change(|s| s.phase = Phase::Failed(e.why));
        }
    }
}

/// The last read of the feed.
#[derive(Clone, Copy)]
struct Checked {
    at: u64,
    failed: bool,
}

/// Whether the next read is due: at start, then a day after the last one, an hour after one that
/// failed. A clock set back reads again rather than wait until it catches up.
fn due(last: Option<Checked>, now: u64) -> bool {
    last.is_none_or(|l| now < l.at || now - l.at >= if l.failed { RETRY } else { INTERVAL })
}

/// Waits until a check is due or asked for; true for one that was asked for.
fn wait_for_check(automatic: bool, last: Option<Checked>) -> bool {
    let Some(mut s) = shared() else { return false };
    loop {
        if std::mem::take(&mut s.due) {
            return true;
        }
        if automatic && due(last, now()) {
            return false;
        }
        s = ASKED.wait_timeout(s, TICK).unwrap_or_else(PoisonError::into_inner).0;
    }
}

/// What a check does about the version the feed names.
#[derive(Debug, PartialEq)]
enum Step {
    /// Nothing newer for this copy; a version that is ready stays so.
    Nothing,
    /// Nothing newer, and the version that is ready was halted.
    Withdraw,
    Download,
}

/// What this copy knows as it decides.
struct Copy<'a> {
    current: &'a str,
    ready: Option<&'a str>,
    skip: Option<&'a str>,
    bucket: u8,
    /// The person asked for the check.
    asked: bool,
}

fn decide(offered: &str, share: u8, copy: &Copy<'_>) -> Step {
    let halted = share == 0;
    if let Some(ready) = copy.ready
        && (newer(ready, offered) || (halted && ready == offered))
    {
        // The feed is an earlier release's again, or offers this one to nobody.
        return Step::Withdraw;
    }
    let reaches = !halted && (copy.asked || (copy.bucket < share && copy.skip != Some(offered)));
    if newer(offered, copy.current) && copy.ready != Some(offered) && reaches { Step::Download } else { Step::Nothing }
}

fn check(name: &str, feed_url: &str, settings: &Path, downloads: &Path, asked: bool) -> Result<(), Failure> {
    let began = now();
    let bytes = fetch(feed_url, FEED_MAX, None, "=https")
        .map_err(|f| Failure { why: if f.why == Why::Damaged { Why::Feed } else { f.why }, detail: f.detail })?;
    let feed = Feed::parse(&bytes, feed_url, platform()).map_err(|detail| Failure { why: Why::Feed, detail })?;
    let share = feed.rollout.share(now());
    let saved = Saved::load(settings);
    let ready = shared().and_then(|s| s.ready.as_ref().map(|r| r.version.clone()));
    let copy = Copy { current: VERSION, ready: ready.as_deref(), skip: saved.skip.as_deref(), bucket: Saved::bucket(settings), asked };
    match decide(&feed.version, share, &copy) {
        Step::Nothing => change(|s| s.phase = Phase::UpToDate),
        Step::Withdraw => {
            log::info!("updates: {name} {} was withdrawn", ready.unwrap_or_default());
            change(|s| {
                s.ready = None;
                s.phase = Phase::UpToDate;
            });
        }
        Step::Download => {
            let tried = saved.tried.filter(|_| !asked);
            if !held_back(tried.as_ref(), &feed.version, began) {
                return take(name, feed, settings, downloads, began);
            }
            log::info!("updates: {name} {} was downloaded within the day and did not install", feed.version);
            // The person gets it by hand.
            change(|s| s.phase = feed.available());
        }
    }
    Ok(())
}

/// Whether `version` was downloaded whole within the day before `now`, and this copy still runs an
/// earlier one: it did not install. A download that broke off holds nothing back.
fn held_back(tried: Option<&Tried>, version: &str, now: u64) -> bool {
    tried.is_some_and(|t| t.version == version && now >= t.at && now - t.at < INTERVAL)
}

/// Downloads the version `feed` names and readies it, or says that it exists where this copy can't
/// install it.
fn take(name: &str, feed: Feed, settings: &Path, downloads: &Path, began: u64) -> Result<(), Failure> {
    let available = feed.available();
    let version = feed.version;
    log::info!("updates: {name} {version} is available");
    let method = Method::for_this_copy(name).filter(|method| {
        let fits = method.fits();
        if let Err(e) = &fits {
            log::warn!("updates: {name} {version} can't install itself here: {e}");
        }
        fits.is_ok()
    });
    let (Some(asset), Some(method)) = (feed.asset, method) else {
        change(|s| {
            s.phase = available;
            s.hidden = false;
        });
        return Ok(());
    };
    change(|s| s.phase = Phase::Downloading { version: version.clone() });
    let file = fetch_whole(&asset, settings, downloads, &version, began, "=https")?;
    // The file about to be staged takes the place of an earlier version's.
    change(|s| s.ready = None);
    let prepared = method.prepare(&file, downloads);
    change(|s| {
        s.hidden = false;
        match prepared {
            Ok(install) => {
                s.ready = Some(Ready { version, install });
                s.phase = Phase::Idle;
            }
            Err(e) => {
                log::warn!("updates: {name} {version} can't install itself here: {e}");
                s.phase = available;
            }
        }
    });
    Ok(())
}

/// Downloads `version`'s file, and notes that it arrived whole: an install that does not take must not
/// download it again at every start.
fn fetch_whole(asset: &Asset, settings: &Path, downloads: &Path, version: &str, began: u64, proto: &str) -> Result<PathBuf, Failure> {
    std::fs::create_dir_all(downloads).map_err(|e| Failure { why: Why::Disk, detail: format!("{}: {e}", downloads.display()) })?;
    let file = downloads.join(&asset.name);
    download(asset, &file, proto)?;
    Saved::update(settings, |s| s.tried = Some(Tried { version: version.into(), at: began }));
    Ok(file)
}

/// A copy the system's package manager installed (.deb, .rpm, from our repositories): it updates
/// with the system, so the notice only says a new version exists.
fn packaged() -> bool {
    std::env::consts::OS == "linux"
        && std::env::var_os("APPIMAGE").is_none()
        && std::env::current_exe().is_ok_and(|exe| exe.starts_with("/usr/") || exe.starts_with("/opt/"))
}

/// The feed's entry for this platform (`release.py`), or `None` where the app can't update itself.
fn platform() -> Option<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", _) => Some("macos-universal"),
        ("windows", "x86_64") => Some("windows-x64"),
        ("windows", "aarch64") => Some("windows-arm64"),
        ("linux", "x86_64") => Some("linux-x86_64"),
        ("linux", "aarch64") => Some("linux-aarch64"),
        _ => None,
    }
}

#[derive(Debug, PartialEq)]
struct Feed {
    version: String,
    /// The release's page, for a copy that can't install the update itself.
    page: String,
    asset: Option<Asset>,
    /// Which copies are offered the update; a copy whose bucket is below the share takes it.
    rollout: Rollout,
}

/// The share of copies, in percent, a release is offered to.
#[derive(Debug, PartialEq)]
enum Rollout {
    Fixed(u8),
    /// `(hours since publishing, share)`, hours rising: the last step reached gives the share.
    Steps {
        published: u64,
        steps: Vec<(u64, u8)>,
    },
}

impl Rollout {
    /// The feed's `rollout`: none offers the update to every copy (feeds from before staged
    /// releases); a whole number is a fixed share; a list of `[hours, share]` steps counts from
    /// `published` (seconds since 1970). Anything malformed is `None`: the check failed, so a broken
    /// feed offers the update to nobody and nobody is told that there is none.
    fn parse(rollout: Option<&serde_json::Value>, published: Option<&serde_json::Value>) -> Option<Rollout> {
        let Some(rollout) = rollout else { return Some(Rollout::Fixed(100)) };
        if let Some(share) = rollout.as_u64() {
            return Some(Rollout::Fixed(u8::try_from(share.min(100)).unwrap_or(100)));
        }
        let steps: Option<Vec<(u64, u8)>> = rollout.as_array().and_then(|list| {
            list.iter()
                .map(|step| {
                    let pair = step.as_array().filter(|p| p.len() == 2)?;
                    let hours = pair.first()?.as_u64()?;
                    let share = u8::try_from(pair.get(1)?.as_u64()?).ok().filter(|&s| s <= 100)?;
                    Some((hours, share))
                })
                .collect()
        });
        let rising = |s: &[(u64, u8)]| s.windows(2).all(|w| matches!(w, [a, b] if a.0 < b.0 && a.1 <= b.1));
        match (steps, published.and_then(|p| p.as_u64())) {
            (Some(steps), Some(published)) if !steps.is_empty() && rising(&steps) => Some(Rollout::Steps { published, steps }),
            _ => None,
        }
    }

    /// The share at `now` (seconds since 1970); before the first step, none.
    fn share(&self, now: u64) -> u8 {
        match self {
            Rollout::Fixed(share) => *share,
            Rollout::Steps { published, steps } => {
                let hours = now.saturating_sub(*published) / 3600;
                steps.iter().take_while(|(after, _)| *after <= hours).last().map_or(0, |&(_, share)| share)
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Asset {
    name: String,
    url: String,
    sha256: String,
    size: u64,
}

impl Feed {
    /// The notice for a copy that can't install the version itself.
    fn available(&self) -> Phase {
        Phase::Available { version: self.version.clone(), page: self.page.clone(), packaged: packaged() }
    }

    /// Reads the feed fetched from `feed_url`. Only this app's release files are taken, from where
    /// the feed is (`Home`), under plain file names.
    fn parse(bytes: &[u8], feed_url: &str, platform: Option<&str>) -> Result<Feed, String> {
        let home = Home::of(feed_url).ok_or_else(|| format!("not a release feed: {feed_url}"))?;
        let v: serde_json::Value = serde_json::from_slice(bytes).map_err(|e| format!("the feed: {e}"))?;
        let version = v.get("version").and_then(|v| v.as_str()).filter(|s| parse_version(s).is_some());
        let version = version.ok_or("the feed names no version")?.to_owned();
        let asset = platform.and_then(|p| v.get("assets")?.get(p)).and_then(|a| {
            let name = a.get("name")?.as_str()?;
            let url = a.get("url")?.as_str()?;
            let sha256 = a.get("sha256")?.as_str()?.to_ascii_lowercase();
            let size = a.get("size")?.as_u64()?;
            let plain = !name.starts_with('.') && name.len() < 200 && name.chars().all(|c| c.is_ascii_alphanumeric() || "._+-".contains(c));
            let ours = home.serves(url, &version, name);
            let sum = sha256.len() == 64 && sha256.chars().all(|c| c.is_ascii_hexdigit());
            (plain && ours && sum && size > 0 && size <= FILE_MAX).then(|| Asset { name: name.into(), url: url.into(), sha256, size })
        });
        let rollout = Rollout::parse(v.get("rollout"), v.get("published")).ok_or("the feed's rollout is not one")?;
        let page = home.page(&version, v.get("notes").and_then(|n| n.as_str()));
        Ok(Feed { page, version, asset, rollout })
    }
}

/// Where a feed's release files come from, by the feed's own address.
#[derive(Debug, PartialEq)]
enum Home {
    /// Our download host, `https://<host>/feeds/<app>/latest.json`: the files of a version are at
    /// `https://<host>/releases/<app>/<version>/<name>`.
    Downloads { host: String, app: String },
    /// A GitHub repository, `https://github.com/<owner>/<repo>/releases/latest/download/latest.json`:
    /// its releases' files. `repo` is `https://github.com/<owner>/<repo>/`.
    GitHub { repo: String },
}

impl Home {
    fn of(feed_url: &str) -> Option<Home> {
        let rest = feed_url.strip_prefix("https://")?;
        if let Some((host, path)) = rest.split_once('/')
            && let Some(app) = path.strip_prefix("feeds/").and_then(|p| p.strip_suffix("/latest.json"))
        {
            let plain = |s: &str, extra: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || extra.contains(c));
            return (plain(host, ".-") && plain(app, "-")).then(|| Home::Downloads { host: host.into(), app: app.into() });
        }
        let i = rest.find("/releases/")?;
        Some(Home::GitHub { repo: feed_url.get(..8 + i + 1)?.into() })
    }

    /// Whether `url` is the file `name` of release `version` here.
    fn serves(&self, url: &str, version: &str, name: &str) -> bool {
        match self {
            Home::Downloads { host, app } => url == format!("https://{host}/releases/{app}/{version}/{name}"),
            Home::GitHub { repo } => url.starts_with(&format!("{repo}releases/download/")) && url.ends_with(&format!("/{name}")),
        }
    }

    /// The release's page: on GitHub, made from the version; from our host, the feed's `notes`
    /// when they are this app's page of that release on GitHub or a page on this host, else the
    /// host's front page.
    fn page(&self, version: &str, notes: Option<&str>) -> String {
        match self {
            Home::Downloads { host, app } => {
                let front = format!("https://{host}/");
                let ours = |n: &&str| {
                    let release = n.starts_with("https://github.com/") && n.ends_with(&format!("/{app}/releases/tag/v{version}"));
                    (release || n.starts_with(&front)) && n.len() < 300 && n.chars().all(|c| c.is_ascii_alphanumeric() || "-._~/:".contains(c))
                };
                notes.filter(ours).map_or(front.clone(), str::to_owned)
            }
            Home::GitHub { repo } => format!("{repo}releases/tag/v{version}"),
        }
    }
}

/// `major.minor.patch`, the only form our releases take; anything else never counts as newer.
fn parse_version(s: &str) -> Option<(u64, u64, u64)> {
    let mut parts = s.split('.').map(|p| if p.chars().all(|c| c.is_ascii_digit()) { p.parse().ok() } else { None });
    let v = (parts.next()??, parts.next()??, parts.next()??);
    parts.next().is_none().then_some(v)
}

fn newer(candidate: &str, current: &str) -> bool {
    matches!((parse_version(candidate), parse_version(current)), (Some(a), Some(b)) if a > b)
}

// ---------------------------------------------------------------------------------------------
// What `update.json` in the settings folder keeps.

#[derive(Debug, PartialEq)]
struct Saved {
    enabled: bool,
    /// The version the user chose to skip.
    skip: Option<String>,
    /// This copy's place in a staged rollout, 0 to 99, drawn once and kept.
    bucket: Option<u8>,
    /// The version that was last installed by itself while no window was open.
    unattended: Option<String>,
    tried: Option<Tried>,
}

/// The last version that was downloaded whole. A copy that still runs an earlier one could not
/// install it.
#[derive(Clone, Debug, PartialEq)]
struct Tried {
    version: String,
    /// When its check began, in seconds since 1970.
    at: u64,
}

impl Saved {
    fn path(settings: &Path) -> PathBuf {
        settings.join("update.json")
    }

    fn load(settings: &Path) -> Saved {
        let v: serde_json::Value = std::fs::read(Self::path(settings)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Saved {
            enabled: v.get("enabled").and_then(|e| e.as_bool()).unwrap_or(true),
            skip: v.get("skip").and_then(|s| s.as_str()).map(str::to_owned),
            bucket: v.get("bucket").and_then(|b| b.as_u64()).filter(|&b| b < 100).and_then(|b| u8::try_from(b).ok()),
            unattended: v.get("unattended").and_then(|s| s.as_str()).map(str::to_owned),
            tried: v.get("tried").and_then(|t| {
                let version = t.get("version")?.as_str()?.to_owned();
                Some(Tried { version, at: t.get("at")?.as_u64()? })
            }),
        }
    }

    /// This copy's rollout bucket: the kept one, or a new one drawn and kept (the same for the
    /// whole run where `update.json` can't be written). Drawn from the clock and the process,
    /// hashed, so copies spread evenly without a random-number dependency.
    fn bucket(settings: &Path) -> u8 {
        static DRAWN: OnceLock<u8> = OnceLock::new();
        if let Some(bucket) = Saved::load(settings).bucket {
            return bucket;
        }
        let bucket = *DRAWN.get_or_init(|| {
            #[allow(clippy::disallowed_methods)]
            let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
            let mut h = Sha256::new();
            h.update(&nanos.to_le_bytes());
            h.update(&std::process::id().to_le_bytes());
            h.update(settings.as_os_str().as_encoded_bytes());
            let d = h.finish();
            u8::try_from(u16::from_le_bytes([d[0], d[1]]) % 100).unwrap_or(0)
        });
        Saved::update(settings, |saved| saved.bucket = Some(bucket));
        Saved::load(settings).bucket.unwrap_or(bucket)
    }

    /// Reads, changes and writes the file, so the check and the notice don't undo each other.
    fn update(settings: &Path, change: impl FnOnce(&mut Saved)) {
        let mut saved = Saved::load(settings);
        change(&mut saved);
        let tried = saved.tried.map(|t| serde_json::json!({"version": t.version, "at": t.at}));
        let json = serde_json::json!({
            "enabled": saved.enabled, "skip": saved.skip, "bucket": saved.bucket, "unattended": saved.unattended, "tried": tried,
        });
        let path = Self::path(settings);
        let tmp = settings.join(format!(".update.json.{}.tmp", std::process::id()));
        let written =
            std::fs::create_dir_all(settings).and_then(|()| std::fs::write(&tmp, json.to_string())).and_then(|()| std::fs::rename(&tmp, &path));
        if let Err(e) = written {
            let _ = std::fs::remove_file(&tmp);
            log::warn!("updates: {}: {e}", path.display());
        }
    }
}

// The desktop apps only; never in a web build, where the clock traps (some upstream clippy.toml
// files disallow it for that).
#[allow(clippy::disallowed_methods)]
fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

// ---------------------------------------------------------------------------------------------
// Downloads.

/// Fetches `url` over the protocols `proto` allows (curl's `--proto`): into `to`, or returned.
fn fetch(url: &str, max: u64, to: Option<&Path>, proto: &str) -> Result<Vec<u8>, Failure> {
    let mut cmd = Command::new(tool("curl"));
    cmd.args(["--fail", "--location", "--silent", "--show-error", "--connect-timeout", "30"])
        // A stalled transfer gives up after a minute below 1 kB/s.
        .args(["--speed-limit", "1024", "--speed-time", "60"])
        .args(["--proto", proto, "--proto-redir", proto])
        .arg("--max-filesize")
        .arg(max.to_string())
        .arg("--user-agent")
        .arg(format!("facthory-update/{VERSION}"));
    if let Some(to) = to {
        cmd.arg("--output").arg(to);
    }
    let out = started(cmd.arg(url)).map_err(|detail| Failure { why: Why::Connection, detail })?;
    if !out.status.success() {
        return Err(Failure { why: why_curl_failed(out.status.code()), detail: failed(&cmd, &out) });
    }
    if out.stdout.len() as u64 > max {
        return Err(Failure { why: Why::Damaged, detail: format!("{url}: larger than {max} bytes") });
    }
    Ok(out.stdout)
}

/// What curl's exit code says went wrong.
fn why_curl_failed(code: Option<i32>) -> Why {
    match code {
        // CURLE_WRITE_ERROR: the disk is full, or the folder can't be written.
        Some(23) => Why::Disk,
        // CURLE_FILESIZE_EXCEEDED: more than the feed says.
        Some(63) => Why::Damaged,
        _ => Why::Connection,
    }
}

/// Downloads the asset to `file`, which holds it only once its size and SHA-256 match the feed.
fn download(asset: &Asset, file: &Path, proto: &str) -> Result<(), Failure> {
    let part = file.with_file_name(format!("{}.part", asset.name));
    let _ = std::fs::remove_file(&part);
    let disk = |detail| Failure { why: Why::Disk, detail };
    let damaged = |detail| Failure { why: Why::Damaged, detail };
    let checked = fetch(&asset.url, asset.size, Some(&part), proto).and_then(|_| sha256_file(&part).map_err(disk)).and_then(|(size, sum)| {
        if size != asset.size {
            Err(damaged(format!("{}: {size} bytes, the feed says {}", asset.name, asset.size)))
        } else if sum != asset.sha256 {
            Err(damaged(format!("{}: SHA-256 {sum}, the feed says {}", asset.name, asset.sha256)))
        } else {
            std::fs::rename(&part, file).map_err(|e| disk(format!("{}: {e}", file.display())))
        }
    });
    if checked.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    checked
}

fn sha256_file(path: &Path) -> Result<(u64, String), String> {
    use std::io::Read;
    let mut f = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let (mut hasher, mut buf, mut size) = (Sha256::new(), vec![0u8; 1 << 16], 0u64);
    loop {
        let n = f.read(&mut buf).map_err(|e| format!("{}: {e}", path.display()))?;
        let Some(chunk) = buf.get(..n).filter(|c| !c.is_empty()) else { break };
        hasher.update(chunk);
        size += n as u64;
    }
    Ok((size, hasher.finish().iter().map(|b| format!("{b:02x}")).collect()))
}

/// SHA-256 (FIPS 180-4).
struct Sha256 {
    state: [u32; 8],
    /// The bytes of an unfinished block.
    pending: Vec<u8>,
    len: u64,
}

const K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3,
    0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13,
    0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208,
    0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

impl Sha256 {
    fn new() -> Sha256 {
        let state = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
        Sha256 { state, pending: Vec::with_capacity(64), len: 0 }
    }

    fn update(&mut self, data: &[u8]) {
        self.len = self.len.wrapping_add(data.len() as u64);
        let (head, rest) = data.split_at((64 - self.pending.len()).min(data.len()));
        self.pending.extend_from_slice(head);
        if self.pending.len() < 64 {
            return;
        }
        if let Ok(block) = <[u8; 64]>::try_from(self.pending.as_slice()) {
            self.block(&block);
        }
        self.pending.clear();
        let (blocks, remainder) = rest.as_chunks::<64>();
        for b in blocks {
            self.block(b);
        }
        self.pending.extend_from_slice(remainder);
    }

    fn finish(mut self) -> [u8; 32] {
        let bits = self.len.wrapping_mul(8);
        let mut tail = std::mem::take(&mut self.pending);
        tail.push(0x80);
        while tail.len() % 64 != 56 {
            tail.push(0);
        }
        tail.extend_from_slice(&bits.to_be_bytes());
        for b in tail.as_chunks::<64>().0 {
            self.block(b);
        }
        let mut out = [0u8; 32];
        for (o, s) in out.as_chunks_mut::<4>().0.iter_mut().zip(self.state) {
            *o = s.to_be_bytes();
        }
        out
    }

    fn block(&mut self, block: &[u8; 64]) {
        let mut w = [0u32; 64];
        for (wi, c) in w.iter_mut().zip(block.as_chunks::<4>().0) {
            *wi = u32::from_be_bytes(*c);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = self.state;
        for (k, wi) in K.iter().zip(w) {
            let t1 = h
                .wrapping_add(e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25))
                .wrapping_add((e & f) ^ (!e & g))
                .wrapping_add(*k)
                .wrapping_add(wi);
            let t2 = (a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22)).wrapping_add((a & b) ^ (a & c) ^ (b & c));
            (h, g, f, e, d, c, b, a) = (g, f, e, d.wrapping_add(t1), c, b, a, t1.wrapping_add(t2));
        }
        for (s, v) in self.state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
            *s = s.wrapping_add(v);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Installing, per platform.

impl Method {
    fn for_this_copy(name: &str) -> Option<Method> {
        let exe = std::env::current_exe().ok()?;
        match std::env::consts::OS {
            "macos" => {
                // `…/Facthory Page.app/Contents/MacOS/<binary>`; a copy macOS runs from a random
                // read-only path (App Translocation) can't replace itself.
                let bundle = exe.parent()?.parent()?.parent()?.to_path_buf();
                let ok = bundle.extension().is_some_and(|e| e == "app") && !bundle.to_string_lossy().contains("/AppTranslocation/");
                ok.then_some(Method::Bundle(bundle))
            }
            "windows" => {
                // The installer's own record decides: it writes the folder under HKLM for a copy
                // installed for everyone, under HKCU for the current account's, wherever it is.
                let recorded = [("HKLM", true), ("HKCU", false)]
                    .into_iter()
                    .find(|(hive, _)| recorded_install_dir(hive, name).is_some_and(|dir| exe.starts_with(dir)))
                    .map(|(_, machine)| machine);
                let program_files: Vec<PathBuf> =
                    ["ProgramFiles", "ProgramW6432"].into_iter().filter_map(std::env::var_os).map(PathBuf::from).collect();
                let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
                recorded.or_else(|| msi_scope(&exe, &program_files, local.as_deref())).map(|machine| Method::Msi { exe, machine })
            }
            "linux" => {
                let target = PathBuf::from(std::env::var_os("APPIMAGE")?);
                target.is_file().then_some(Method::AppImage(target))
            }
            _ => None,
        }
    }

    /// Whether an update can take this copy's place, before it is downloaded: the folder takes a
    /// new file, and on macOS the copy is signed, which the new version is compared with.
    fn fits(&self) -> Result<(), String> {
        match self {
            Method::Bundle(bundle) => takes_a_file(bundle).and_then(|()| team_id(bundle)).map(|_| ()),
            Method::AppImage(target) => takes_a_file(target),
            // The installer asks for the rights it needs.
            Method::Msi { .. } => Ok(()),
        }
    }

    /// Checks the downloaded `file` and readies it to install at quit.
    fn prepare(&self, file: &Path, downloads: &Path) -> Result<Install, String> {
        match self {
            Method::Bundle(bundle) => prepare_bundle(file, bundle, downloads),
            Method::Msi { exe, machine } => {
                windows_same_signer(file, exe)?;
                Ok(Install::Msi { msi: file.to_path_buf(), exe: exe.clone(), machine: *machine })
            }
            Method::AppImage(target) => {
                let staged = staged_beside(target);
                std::fs::copy(file, &staged).map_err(|e| format!("{}: {e}", staged.display()))?;
                make_executable(&staged)?;
                Ok(Install::AppImage { staged, target: target.clone() })
            }
        }
    }
}

/// The folder the installer recorded for `product` (`Software\<product>`, value `InstallDir`) in
/// `hive`: `HKLM` for a copy installed for everyone, `HKCU` for the current account's.
fn recorded_install_dir(hive: &str, product: &str) -> Option<PathBuf> {
    let key = format!(r"{hive}\Software\{product}");
    let out = output(Command::new(windows_tool("reg.exe")).args(["query", &key, "/v", "InstallDir"])).ok()?;
    reg_value(&String::from_utf8_lossy(&out.stdout), "InstallDir").map(PathBuf::from)
}

/// A string value in `reg query`'s output, whose line reads `    <name>    REG_SZ    <value>`.
fn reg_value(text: &str, name: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let rest = line.trim_start().strip_prefix(name)?.trim_start();
        let value = rest.strip_prefix("REG_EXPAND_SZ").or_else(|| rest.strip_prefix("REG_SZ"))?.trim();
        (!value.is_empty()).then(|| value.to_owned())
    })
}

/// Opens a web page in the person's browser through the system, which works in every app (egui's
/// own link opening needs a feature not every app is built with). Only https addresses.
fn open_link(url: &str) {
    if !url.starts_with("https://") {
        return;
    }
    let mut cmd = match std::env::consts::OS {
        "macos" => Command::new(tool("open")),
        "windows" => {
            let mut c = Command::new(windows_tool("rundll32.exe"));
            c.arg("url.dll,FileProtocolHandler");
            c
        }
        _ => Command::new("xdg-open"),
    };
    if let Err(e) = detach(cmd.arg(url)) {
        log::warn!("updates: {e}");
    }
}

/// How the MSI installed `exe` by where it is, when the installer's record does not say: for everyone (`Some(true)`, under Program Files) or for the current
/// account (`Some(false)`, under `%LOCALAPPDATA%\Programs`, the installer's default). Any other copy,
/// a portable zip, isn't the MSI's to upgrade (`None`).
fn msi_scope(exe: &Path, program_files: &[PathBuf], local_app_data: Option<&Path>) -> Option<bool> {
    if program_files.iter().any(|d| exe.starts_with(d)) {
        return Some(true);
    }
    local_app_data.filter(|d| exe.starts_with(d.join("Programs"))).map(|_| false)
}

/// Where the new version waits, hidden beside the one it replaces, so the swap is a rename.
fn staged_beside(path: &Path) -> PathBuf {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    path.with_file_name(format!(".{name}.update"))
}

/// Whether the folder of `path` takes a new entry. Tried rather than read from its permissions: a
/// read-only volume and an access list don't show there.
fn takes_a_file(path: &Path) -> Result<(), String> {
    let probe = path.with_file_name(format!(".facthory-update-{}", std::process::id()));
    std::fs::File::create_new(&probe).map_err(|e| format!("{}: {e}", probe.display()))?;
    let _ = std::fs::remove_file(&probe);
    Ok(())
}

fn remove_any(path: &Path) {
    let _ = if path.is_dir() { std::fs::remove_dir_all(path) } else { std::fs::remove_file(path) };
}

/// Mounts the disk image, checks the app in it and copies it beside this one.
fn prepare_bundle(dmg: &Path, bundle: &Path, downloads: &Path) -> Result<Install, String> {
    let name = bundle.file_name().ok_or("no app bundle")?;
    let mount = downloads.join("mount");
    std::fs::create_dir_all(&mount).map_err(|e| format!("{}: {e}", mount.display()))?;
    let mut attach = Command::new("/usr/bin/hdiutil");
    output(attach.args(["attach", "-nobrowse", "-readonly", "-noautoopen", "-mountpoint"]).arg(&mount).arg(dmg))?;
    let staged = staged_beside(bundle);
    let copied = copy_checked_app(&mount.join(name), bundle, &staged);
    let _ = output(Command::new("/usr/bin/hdiutil").args(["detach", "-quiet"]).arg(&mount));
    if copied.is_err() {
        remove_any(&staged);
    }
    copied.map(|()| Install::Bundle { staged, bundle: bundle.to_path_buf() })
}

/// The new app passes macOS's strict signature check, has this app's Apple team, and is copied
/// to `staged`.
fn copy_checked_app(new_app: &Path, bundle: &Path, staged: &Path) -> Result<(), String> {
    output(Command::new("/usr/bin/codesign").args(["--verify", "--deep", "--strict"]).arg(new_app))?;
    let (theirs, ours) = (team_id(new_app)?, team_id(bundle)?);
    if theirs != ours {
        return Err(format!("the update is signed by team {theirs}, this app by {ours}"));
    }
    remove_any(staged);
    output(Command::new("/usr/bin/ditto").arg(new_app).arg(staged)).map(|_| ())
}

/// The Apple team that signed an app (`codesign -dv`); an unsigned app has none, and so no update.
fn team_id(app: &Path) -> Result<String, String> {
    let out = output(Command::new("/usr/bin/codesign").args(["-dv", "--verbose=2"]).arg(app))?;
    let text = String::from_utf8_lossy(&out.stderr);
    text.lines()
        .find_map(|l| l.strip_prefix("TeamIdentifier="))
        .map(str::trim)
        .filter(|t| !t.is_empty() && *t != "not set")
        .map(str::to_owned)
        .ok_or_else(|| format!("{} has no Developer ID signature", app.display()))
}

/// The installer's Authenticode signature is valid and has this app's signer.
fn windows_same_signer(msi: &Path, exe: &Path) -> Result<(), String> {
    const SCRIPT: &str = "$ErrorActionPreference = 'Stop'
$new = Get-AuthenticodeSignature -LiteralPath $env:FACTHORY_NEW
$ours = Get-AuthenticodeSignature -LiteralPath $env:FACTHORY_OURS
if ($new.Status -ne 'Valid') { [Console]::Error.WriteLine('the installer is not validly signed: ' + $new.Status); exit 3 }
if ($ours.Status -ne 'Valid') { [Console]::Error.WriteLine('this app is not validly signed: ' + $ours.Status); exit 3 }
if ($new.SignerCertificate.Subject -ne $ours.SignerCertificate.Subject) { [Console]::Error.WriteLine('the installer is signed by ' + $new.SignerCertificate.Subject); exit 3 }";
    let mut cmd = Command::new(windows_tool(r"WindowsPowerShell\v1.0\powershell.exe"));
    cmd.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-EncodedCommand"])
        .arg(encoded_command(SCRIPT))
        .env("FACTHORY_NEW", msi)
        .env("FACTHORY_OURS", exe);
    output(&mut cmd).map(|_| ())
}

/// Puts the new app bundle in the old one's place once the app has ended, and opens it if asked.
/// The old bundle moves aside and comes back if the new one can't take its place; an app that
/// restarts opens again either way.
const SWAP_BUNDLE: &str = r#"while kill -0 "$FACTHORY_PID" 2>/dev/null; do sleep 0.2; done
rm -rf "$FACTHORY_OLD"
if mv "$FACTHORY_BUNDLE" "$FACTHORY_OLD"; then
  if mv "$FACTHORY_STAGED" "$FACTHORY_BUNDLE"; then rm -rf "$FACTHORY_OLD"; else mv "$FACTHORY_OLD" "$FACTHORY_BUNDLE"; fi
fi
case "$FACTHORY_RESTART" in
  window) "$FACTHORY_OPEN" "$FACTHORY_BUNDLE" ;;
  no-window) "$FACTHORY_OPEN" -g "$FACTHORY_BUNDLE" --args "$FACTHORY_WITHOUT_WINDOW" ;;
esac"#;

/// The process that runs [`SWAP_BUNDLE`]; `open` is the system's `open`.
fn swap_bundle(staged: &Path, bundle: &Path, restart: Restart, pid: u32, open: &str) -> Command {
    let old = bundle.with_file_name(format!(".{}.old", bundle.file_name().map(|n| n.to_string_lossy()).unwrap_or_default()));
    let mut cmd = Command::new("/bin/sh");
    cmd.args(["-c", SWAP_BUNDLE])
        .env("FACTHORY_PID", pid.to_string())
        .env("FACTHORY_BUNDLE", bundle)
        .env("FACTHORY_STAGED", staged)
        .env("FACTHORY_OLD", old)
        .env("FACTHORY_OPEN", open)
        .env("FACTHORY_WITHOUT_WINDOW", WITHOUT_WINDOW)
        .env(
            "FACTHORY_RESTART",
            match restart {
                Restart::No => "no",
                Restart::Yes => "window",
                Restart::WithoutWindow => "no-window",
            },
        );
    cmd
}

/// Opens `target` once process `pid` has ended (Linux).
fn open_after(target: &Path, pid: u32) -> Command {
    let mut cmd = Command::new("/bin/sh");
    cmd.args(["-c", r#"while kill -0 "$FACTHORY_PID" 2>/dev/null; do sleep 0.2; done; exec "$FACTHORY_TARGET""#])
        .env("FACTHORY_PID", pid.to_string())
        .env("FACTHORY_TARGET", target);
    cmd
}

/// Starts the install, which waits for this process to end, and reopens the app as `restart` says.
fn finish(install: &Install, restart: Restart) -> Result<(), String> {
    let pid = std::process::id();
    match install {
        Install::Bundle { staged, bundle } => detach(&mut swap_bundle(staged, bundle, restart, pid, "/usr/bin/open")),
        Install::Msi { msi, exe, machine } => {
            // msiexec upgrades in place and keeps the app's files until this process has ended. A
            // copy installed for everyone asks for an administrator and needs ALLUSERS=1, without
            // which the installer refuses a silent update of it; one installed for the current
            // account (the default) updates without asking.
            const SCRIPT: &str = "Wait-Process -Id $env:FACTHORY_PID -ErrorAction SilentlyContinue
$msi = '\"' + $env:FACTHORY_MSI + '\"'
$list = @('/i', $msi, '/passive', '/norestart')
if ($env:FACTHORY_ALLUSERS -eq '1') { $list += 'ALLUSERS=1' }
$p = Start-Process -FilePath $env:FACTHORY_MSIEXEC -ArgumentList $list -Wait -PassThru
if ($env:FACTHORY_RESTART -eq '1' -and ($p.ExitCode -eq 0 -or $p.ExitCode -eq 3010)) { Start-Process -FilePath $env:FACTHORY_EXE }";
            let mut cmd = Command::new(windows_tool(r"WindowsPowerShell\v1.0\powershell.exe"));
            cmd.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-WindowStyle", "Hidden", "-EncodedCommand"])
                .arg(encoded_command(SCRIPT))
                .env("FACTHORY_PID", pid.to_string())
                .env("FACTHORY_MSI", msi)
                .env("FACTHORY_MSIEXEC", windows_tool("msiexec.exe"))
                .env("FACTHORY_EXE", exe)
                .env("FACTHORY_ALLUSERS", if *machine { "1" } else { "0" })
                .env("FACTHORY_RESTART", if restart == Restart::No { "0" } else { "1" });
            detach(&mut cmd)
        }
        Install::AppImage { staged, target } => {
            // The running AppImage stays mounted from the file it opened, so the new one can take
            // its name now. It opens once this process has ended, which still holds its files.
            std::fs::rename(staged, target).map_err(|e| format!("{}: {e}", target.display()))?;
            if restart == Restart::No { Ok(()) } else { detach(&mut open_after(target, pid)) }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Processes.

/// A system tool by absolute path where it has a fixed one, so no folder on `PATH` can stand in.
fn tool(name: &str) -> PathBuf {
    match std::env::consts::OS {
        "macos" => Path::new("/usr/bin").join(name),
        "windows" => windows_tool(&format!("{name}.exe")),
        _ => PathBuf::from(name),
    }
}

fn windows_tool(name: &str) -> PathBuf {
    let root = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    root.join("System32").join(name)
}

/// Runs `cmd` to its end without a console window; an exit other than success is an error.
fn output(cmd: &mut Command) -> Result<Output, String> {
    let out = started(cmd)?;
    if out.status.success() { Ok(out) } else { Err(failed(cmd, &out)) }
}

/// Runs `cmd` to its end without a console window, however it ends.
fn started(cmd: &mut Command) -> Result<Output, String> {
    no_window(cmd);
    cmd.stdin(Stdio::null()).output().map_err(|e| format!("{}: {e}", cmd.get_program().to_string_lossy()))
}

fn failed(cmd: &Command, out: &Output) -> String {
    format!("{}: {} {}", cmd.get_program().to_string_lossy(), out.status, String::from_utf8_lossy(&out.stderr).trim())
}

/// Starts `cmd` on its own, to outlive this process.
fn detach(cmd: &mut Command) -> Result<(), String> {
    no_window(cmd);
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(cmd, 0);
    let program = cmd.get_program().to_string_lossy().into_owned();
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map(|_| ()).map_err(|e| format!("{program}: {e}"))
}

#[cfg(windows)]
fn no_window(cmd: &mut Command) {
    // CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP
    std::os::windows::process::CommandExt::creation_flags(cmd, 0x0800_0000 | 0x0000_0200);
}

#[cfg(not(windows))]
fn no_window(_: &mut Command) {}

#[cfg(unix)]
fn make_executable(path: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(not(unix))]
fn make_executable(_: &Path) -> Result<(), String> {
    Ok(())
}

/// A script for PowerShell's `-EncodedCommand`: Base64 of its UTF-16LE text, so no quoting applies.
fn encoded_command(script: &str) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let bytes: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let byte = |i: usize| u32::from(chunk.get(i).copied().unwrap_or(0));
        let n = (byte(0) << 16) | (byte(1) << 8) | byte(2);
        for i in 0..4 {
            out.push(if i <= chunk.len() { char::from(ALPHABET[((n >> (18 - 6 * i)) & 63) as usize]) } else { '=' });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const FEED_URL: &str = "https://github.com/FACTHORYAI/page/releases/latest/download/latest.json";
    const SUM: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    fn feed(name: &str, url: &str) -> Vec<u8> {
        serde_json::json!({
            "name": "Facthory Page", "version": "0.11.0", "date": "2026-11-01",
            "assets": {"linux-x86_64": {"name": name, "url": url, "sha256": SUM.to_uppercase(), "size": 123}}
        })
        .to_string()
        .into_bytes()
    }

    fn temp(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("facthory-update-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn only_a_higher_release_version_is_newer() {
        assert!(newer("0.11.0", "0.10.0"));
        assert!(newer("0.10.1", "0.10.0"));
        assert!(newer("1.0.0", "0.99.99"));
        assert!(!newer("0.10.0", "0.10.0"));
        assert!(!newer("0.9.9", "0.10.0"));
        for odd in ["0.11", "0.11.0.1", "0.11.0-beta.1", "v0.11.0", "", "0.11.x", "+1.0.0"] {
            assert!(!newer(odd, "0.10.0"), "{odd}");
        }
    }

    #[test]
    fn the_feed_gives_this_platforms_file_of_the_same_repository() {
        let url = "https://github.com/FACTHORYAI/page/releases/download/v0.11.0/facthorypage-0.11.0-linux-x86_64.AppImage";
        let f = Feed::parse(&feed("facthorypage-0.11.0-linux-x86_64.AppImage", url), FEED_URL, Some("linux-x86_64")).unwrap();
        assert_eq!(f.version, "0.11.0");
        assert_eq!(f.page, "https://github.com/FACTHORYAI/page/releases/tag/v0.11.0");
        let asset = f.asset.unwrap();
        assert_eq!((asset.url.as_str(), asset.sha256.as_str(), asset.size), (url, SUM, 123));
        // Another platform: the release page only.
        assert_eq!(Feed::parse(&feed("x", url), FEED_URL, Some("windows-x64")).unwrap().asset, None);
    }

    #[test]
    fn the_feed_never_points_elsewhere_or_outside_the_downloads_folder() {
        let parse = |name: &str, url: &str| Feed::parse(&feed(name, url), FEED_URL, Some("linux-x86_64")).unwrap().asset;
        let base = "https://github.com/FACTHORYAI/page/releases/download/v0.11.0/";
        assert_eq!(parse("a.AppImage", "https://example.com/releases/download/v0.11.0/a.AppImage"), None);
        assert_eq!(parse("a.AppImage", "https://github.com/someone/page/releases/download/v0.11.0/a.AppImage"), None);
        assert_eq!(parse("a.AppImage", &format!("{base}b.AppImage")), None);
        for name in ["../a.AppImage", ".a", "a/b", "a\\b", "a b"] {
            assert_eq!(parse(name, &format!("{base}{name}")), None, "{name}");
        }
        assert!(Feed::parse(b"{}", FEED_URL, None).is_err());
        assert!(Feed::parse(b"not json", FEED_URL, None).is_err());
        assert!(Feed::parse(&feed("a", "b"), "http://github.com/FACTHORYAI/page/releases/latest/download/latest.json", None).is_err());
    }

    #[test]
    fn a_download_host_feed_gives_this_apps_file_of_that_version_only() {
        const HOST_FEED: &str = "https://downloads.facthory.com/feeds/page/latest.json";
        let name = "facthorypage-0.11.0-linux-x86_64.AppImage";
        let url = format!("https://downloads.facthory.com/releases/page/0.11.0/{name}");
        let f = Feed::parse(&feed(name, &url), HOST_FEED, Some("linux-x86_64")).unwrap();
        assert_eq!(f.asset.map(|a| a.url), Some(url.clone()));
        assert_eq!(f.page, "https://downloads.facthory.com/");
        let parse = |url: &str| Feed::parse(&feed(name, url), HOST_FEED, Some("linux-x86_64")).unwrap().asset;
        for elsewhere in [
            format!("https://downloads.facthory.com/releases/other/0.11.0/{name}"),
            format!("https://downloads.facthory.com/releases/page/0.10.0/{name}"),
            format!("https://downloads.facthory.com/releases/page/0.11.0/sub/{name}"),
            format!("https://example.com/releases/page/0.11.0/{name}"),
            format!("http://downloads.facthory.com/releases/page/0.11.0/{name}"),
            format!("https://github.com/FACTHORYAI/page/releases/download/v0.11.0/{name}"),
        ] {
            assert_eq!(parse(&elsewhere), None, "{elsewhere}");
        }
        let page = |notes: &str| {
            let mut v: serde_json::Value = serde_json::from_slice(&feed(name, &url)).unwrap();
            v["notes"] = notes.into();
            Feed::parse(v.to_string().as_bytes(), HOST_FEED, None).unwrap().page
        };
        for notes in ["https://github.com/FACTHORYAI/page/releases/tag/v0.11.0", "https://downloads.facthory.com/page/0.11.0"] {
            assert_eq!(page(notes), notes);
        }
        for odd in [
            "https://example.com/page",
            "javascript:alert(1)",
            "https://github.com/a b",
            "https://github.com/FACTHORYAI/other/releases/tag/v0.11.0",
            "https://github.com/FACTHORYAI/page/releases/tag/v0.10.0",
            "https://downloads.facthory.com/\"x",
            "",
        ] {
            assert_eq!(page(odd), "https://downloads.facthory.com/", "{odd}");
        }
        // A GitHub feed's page is always made from the version.
        let mut v: serde_json::Value = serde_json::from_slice(&feed(name, &url)).unwrap();
        v["notes"] = "https://example.com/".into();
        assert_eq!(Feed::parse(v.to_string().as_bytes(), FEED_URL, None).unwrap().page, "https://github.com/FACTHORYAI/page/releases/tag/v0.11.0");
        for odd in [
            "https://downloads.facthory.com/feeds/page/other.json",
            "https://downloads.facthory.com/feeds/latest.json",
            "https://downloads.facthory.com/feeds/../latest.json",
            "https://downloads.facthory.com/feeds/Page/latest.json",
            "https:///feeds/page/latest.json",
            "http://downloads.facthory.com/feeds/page/latest.json",
        ] {
            assert!(Feed::parse(&feed(name, &url), odd, None).is_err(), "{odd}");
        }
    }

    #[test]
    fn saved_state_round_trips() {
        let dir = temp("saved");
        let fresh = Saved { enabled: true, skip: None, bucket: None, unattended: None, tried: None };
        assert_eq!(Saved::load(&dir), fresh);
        Saved::update(&dir, |s| s.unattended = Some("0.10.0".into()));
        Saved::update(&dir, |s| s.skip = Some("0.11.0".into()));
        assert_eq!(
            Saved::load(&dir),
            Saved { enabled: true, skip: Some("0.11.0".into()), bucket: None, unattended: Some("0.10.0".into()), tried: None }
        );
        // The last attempt outlives a restart; one written half counts as none.
        let tried = Tried { version: "0.11.0".into(), at: 1_800_000_000 };
        Saved::update(&dir, |s| s.tried = Some(tried.clone()));
        Saved::update(&dir, |s| s.skip = None);
        assert_eq!(Saved::load(&dir).tried, Some(tried));
        std::fs::write(dir.join("update.json"), r#"{"tried": {"version": "0.11.0"}}"#).unwrap();
        assert_eq!(Saved::load(&dir).tried, None);
        std::fs::write(dir.join("update.json"), r#"{"enabled": false}"#).unwrap();
        assert!(!Saved::load(&dir).enabled);
        // The file of an earlier version, which spaced its checks by it.
        std::fs::write(dir.join("update.json"), r#"{"enabled": true, "last_check": 1766400000, "skip": null, "bucket": 7}"#).unwrap();
        assert_eq!(Saved::load(&dir), Saved { bucket: Some(7), ..fresh });
        std::fs::write(dir.join("update.json"), "garbage").unwrap();
        assert_eq!(Saved::load(&dir), Saved { enabled: true, skip: None, bucket: None, unattended: None, tried: None });
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_version_that_did_not_install_is_downloaded_again_a_day_later() {
        const AT: u64 = 1_800_000_000;
        let tried = Tried { version: "0.11.0".into(), at: AT };
        assert!(held_back(Some(&tried), "0.11.0", AT + 5), "the next start");
        assert!(held_back(Some(&tried), "0.11.0", AT + INTERVAL - 1));
        assert!(!held_back(Some(&tried), "0.11.0", AT + INTERVAL), "a day later");
        assert!(!held_back(Some(&tried), "0.12.0", AT + 5), "another version");
        assert!(!held_back(Some(&tried), "0.11.0", AT - 5), "a clock set back");
    }

    /// Someone on a slow line who opens the app for a moment each day: every start tries again.
    #[cfg(unix)]
    #[test]
    fn a_download_that_breaks_off_holds_nothing_back() {
        let dir = temp("broken-off");
        let (settings, downloads) = (dir.join("settings"), dir.join("downloads"));
        std::fs::create_dir_all(&downloads).unwrap();
        let source = dir.join("source.bin");
        std::fs::write(&source, b"the new version").unwrap();
        let (size, sha256) = sha256_file(&source).unwrap();
        let asset = |url: String| Asset { name: "new.bin".into(), url, sha256: sha256.clone(), size };
        let try_it = |asset| fetch_whole(&asset, &settings, &downloads, "0.11.0", now(), "=file");

        assert!(try_it(asset(format!("file://{}/gone", dir.display()))).is_err());
        assert_eq!(Saved::load(&settings).tried, None);
        assert!(!held_back(Saved::load(&settings).tried.as_ref(), "0.11.0", now()), "the next start downloads it");

        try_it(asset(format!("file://{}", source.display()))).unwrap();
        assert!(held_back(Saved::load(&settings).tried.as_ref(), "0.11.0", now()), "one that arrived and did not install waits a day");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Before anything is downloaded.
    #[cfg(unix)]
    #[test]
    fn an_update_that_cannot_take_this_copys_place_is_not_downloaded() {
        use std::os::unix::fs::PermissionsExt;
        let dir = temp("fits");
        let app = dir.join("app.AppImage");
        std::fs::write(&app, b"old").unwrap();
        assert_eq!(Method::AppImage(app.clone()).fits(), Ok(()));
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "the try leaves nothing behind");
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
        // root writes anywhere.
        if std::fs::File::create_new(dir.join("x")).is_err() {
            assert!(Method::AppImage(app.clone()).fits().is_err(), "a read-only folder");
            assert!(Method::Bundle(app).fits().is_err());
        }
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        // An unsigned app has nothing to compare the new version with.
        #[cfg(target_os = "macos")]
        assert!(Method::Bundle(dir.join("Unsigned.app")).fits().is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A process that hangs as it leaves is ended. In a child: the test's own must go on.
    #[test]
    #[allow(clippy::disallowed_methods)] // native only
    fn the_exit_has_a_limit() {
        const CHILD: &str = "FACTHORY_TEST_EXIT_LIMIT";
        if std::env::var_os(CHILD).is_some() {
            end_within(Duration::from_millis(200));
            std::thread::sleep(Duration::from_secs(60));
            std::process::exit(7);
        }
        let begun = Instant::now();
        let status = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "facthory_update::tests::the_exit_has_a_limit", "--nocapture"])
            .env(CHILD, "1")
            .stdout(Stdio::null())
            .status()
            .unwrap();
        assert!(status.success() && begun.elapsed() < Duration::from_secs(30), "{status} after {:?}", begun.elapsed());

        assert!(wait_at_most(Duration::from_secs(20), || {}));
        assert!(!wait_at_most(Duration::from_millis(20), || std::thread::sleep(Duration::from_secs(5))), "one that hangs is left behind");
    }

    #[test]
    fn the_feed_is_read_at_start_once_a_day_and_soon_after_a_failure() {
        const AT: u64 = 1_800_000_000;
        assert!(due(None, AT), "at start, however short ago the last run read it");
        let last = |failed| Some(Checked { at: AT, failed });
        assert!(!due(last(false), AT + INTERVAL - 1));
        assert!(due(last(false), AT + INTERVAL));
        assert!(!due(last(true), AT + RETRY - 1));
        assert!(due(last(true), AT + RETRY), "a start without a network does not wait a day");
        assert!(due(last(false), AT - 10), "a clock set back");
    }

    #[test]
    fn a_release_reaches_the_copies_its_share_says_and_anyone_who_asks() {
        let copy = Copy { current: "0.20.0", ready: None, skip: None, bucket: 40, asked: false };
        assert_eq!(decide("0.21.0", 100, &copy), Step::Download);
        assert_eq!(decide("0.20.0", 100, &copy), Step::Nothing);
        assert_eq!(decide("0.19.0", 100, &copy), Step::Nothing);
        assert_eq!(decide("0.21.0", 41, &copy), Step::Download);
        assert_eq!(decide("0.21.0", 40, &copy), Step::Nothing, "a step this copy is not in");
        assert_eq!(decide("0.21.0", 100, &Copy { skip: Some("0.21.0"), ..copy }), Step::Nothing);
        assert_eq!(decide("0.22.0", 100, &Copy { skip: Some("0.21.0"), ..copy }), Step::Download);

        let asked = Copy { asked: true, ..copy };
        assert_eq!(decide("0.21.0", 1, &asked), Step::Download, "whatever the steps say");
        assert_eq!(decide("0.21.0", 100, &Copy { skip: Some("0.21.0"), ..asked }), Step::Download, "and a version skipped before");
        assert_eq!(decide("0.20.0", 100, &asked), Step::Nothing);
        assert_eq!(decide("0.21.0", 0, &asked), Step::Nothing, "a halted release reaches nobody");
    }

    #[test]
    fn a_ready_version_stays_until_it_is_halted_or_a_newer_one_comes() {
        for asked in [false, true] {
            let copy = Copy { current: "0.19.0", ready: Some("0.21.0"), skip: None, bucket: 40, asked };
            assert_eq!(decide("0.21.0", 100, &copy), Step::Nothing);
            assert_eq!(decide("0.21.0", 10, &copy), Step::Nothing, "the person asked for it before its step");
            assert_eq!(decide("0.22.0", 100, &copy), Step::Download);
            // A halt makes the release before it the latest again, or its own feed offer it to nobody.
            assert_eq!(decide("0.20.0", 100, &copy), Step::Withdraw);
            assert_eq!(decide("0.21.0", 0, &copy), Step::Withdraw);
        }
    }

    fn state(phase: Phase, ready: Option<&str>, asked: bool) -> Shared {
        let install = Install::AppImage { staged: "/a/.x.update".into(), target: "/a/x".into() };
        Shared {
            name: "Facthory Page",
            settings: None,
            ctx: None,
            phase,
            ready: ready.map(|v| Ready { version: v.into(), install }),
            asked,
            due: false,
            running: true,
            hidden: false,
            restart: Restart::No,
            unattended: None,
        }
    }

    #[test]
    fn a_check_nobody_asked_for_shows_only_what_it_found() {
        let shows = |phase: Phase, ready, asked| View::of(&state(phase, ready, asked));
        let downloading = || Phase::Downloading { version: "0.99.0".into() };
        for quiet in [Phase::Idle, Phase::Checking, Phase::UpToDate, downloading(), Phase::Failed(Why::Connection)] {
            assert_eq!(shows(quiet.clone(), None, false), None, "{quiet:?}");
            assert_eq!(shows(quiet.clone(), Some("0.98.0"), false), Some(View::Ready("0.98.0".into())), "{quiet:?}");
        }
        assert_eq!(shows(Phase::Checking, None, true), Some(View::Checking));
        assert_eq!(shows(Phase::UpToDate, None, true), Some(View::UpToDate));
        assert_eq!(shows(Phase::UpToDate, Some("0.98.0"), true), Some(View::Ready("0.98.0".into())));
        assert_eq!(shows(downloading(), None, true), Some(View::Downloading("0.99.0".into())));
        assert_eq!(shows(Phase::Failed(Why::Damaged), None, true), Some(View::Failed(Why::Damaged)));
        let mut hidden = state(Phase::Idle, Some("0.98.0"), true);
        hidden.hidden = true;
        assert_eq!(View::of(&hidden), None);
    }

    /// The text a view puts on screen, and the size it takes.
    fn drawn(view: &View, german: bool) -> Vec<String> {
        fn texts(shape: &egui::Shape, out: &mut Vec<String>) {
            match shape {
                egui::Shape::Text(t) => out.push(t.galley.text().to_owned()),
                egui::Shape::Vec(v) => v.iter().for_each(|s| texts(s, out)),
                _ => {}
            }
        }
        let ctx = egui::Context::default();
        let input =
            || egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 600.0))), ..Default::default() };
        let words = Words::new("Facthory Page", german);
        let mut out = Vec::new();
        // The first pass sizes the window, the second shows it.
        for _ in 0..2 {
            let mut full = ctx.run_ui(input(), |ui| assert_eq!(view.clone().draw(ui.ctx(), &words), None));
            out.clear();
            full.shapes.iter().for_each(|s| texts(&s.shape, &mut out));
            full.textures_delta.clear(); // not painted
        }
        out
    }

    #[test]
    fn the_notice_says_each_state_in_english_and_german() {
        let available = |packaged| View::Available { version: "0.99.0".into(), page: "https://example.com/".into(), packaged };
        for (view, english, german) in [
            (View::Checking, "Checking for updates…", "Es wird nach Updates gesucht …"),
            (View::UpToDate, "Facthory Page is up to date", "Facthory Page ist auf dem neuesten Stand"),
            (View::Downloading("0.99.0".into()), "Downloading Facthory Page 0.99.0…", "Facthory Page 0.99.0 wird heruntergeladen …"),
            (View::Ready("0.99.0".into()), "Restart to update", "Neu starten und aktualisieren"),
            (available(false), "Download", "Herunterladen"),
            (available(true), "Your system's software updates install it.", "Die Softwareaktualisierung Ihres Systems installiert die neue Version."),
            (View::Failed(Why::Damaged), "The update did not work", "Das Update hat nicht geklappt"),
        ] {
            let (en, de) = (drawn(&view, false), drawn(&view, true));
            assert!(en.iter().any(|t| t == english), "{view:?}: {en:?}");
            assert!(de.iter().any(|t| t == german), "{view:?}: {de:?}");
            // Nothing but the app's name and a version reads the same in both.
            assert!(en.iter().all(|t| !de.contains(t)), "{view:?}: {en:?} {de:?}");
        }
        for why in [Why::Off, Why::Connection, Why::Feed, Why::Damaged, Why::Disk] {
            assert_ne!(Words::new("", false).why(why), Words::new("", true).why(why));
        }
    }

    #[cfg(unix)]
    #[test]
    fn the_new_bundle_takes_the_old_ones_place_and_the_app_opens_as_it_was() {
        let dir = temp("bundle");
        // Stands in for the system's `open`: writes down what it was asked.
        let (open, opened) = (dir.join("open"), dir.join("opened"));
        std::fs::write(&open, format!("#!/bin/sh\nprintf '%s|' \"$@\" > '{}'\n", opened.display())).unwrap();
        make_executable(&open).unwrap();
        let bundle = dir.join("Facthory Page.app");
        let staged = staged_beside(&bundle);
        // A process that has ended, which the install need not wait for.
        let mut ended = Command::new("/bin/sh").args(["-c", "exit 0"]).spawn().unwrap();
        let pid = ended.id();
        ended.wait().unwrap();
        let app = bundle.display().to_string();
        for (restart, asks) in [
            (Restart::No, None),
            (Restart::Yes, Some(format!("{app}|"))),
            (Restart::WithoutWindow, Some(format!("-g|{app}|--args|--without-window|"))),
        ] {
            let _ = std::fs::remove_dir_all(&bundle);
            let _ = std::fs::remove_file(&opened);
            for (at, what) in [(&bundle, "old"), (&staged, "new")] {
                std::fs::create_dir_all(at).unwrap();
                std::fs::write(at.join("version"), what).unwrap();
            }
            output(&mut swap_bundle(&staged, &bundle, restart, pid, &open.to_string_lossy())).unwrap();
            assert_eq!(std::fs::read_to_string(bundle.join("version")).unwrap(), "new", "{restart:?}");
            assert!(!staged.exists());
            assert_eq!(std::fs::read_to_string(&opened).ok(), asks, "{restart:?}");
        }
        // Without the new bundle the old one stays, and an app that restarts still opens.
        let _ = std::fs::remove_file(&opened);
        output(&mut swap_bundle(&staged, &bundle, Restart::WithoutWindow, pid, &open.to_string_lossy())).unwrap();
        assert_eq!(std::fs::read_to_string(bundle.join("version")).unwrap(), "new");
        assert!(opened.exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_feed_says_how_far_the_rollout_reaches() {
        const PUBLISHED: u64 = 1_800_000_000;
        const HOUR: u64 = 3600;
        let with = |rollout: serde_json::Value, published: serde_json::Value| {
            let mut v: serde_json::Value = serde_json::from_slice(&feed("a", "b")).unwrap();
            v["rollout"] = rollout;
            v["published"] = published;
            Feed::parse(v.to_string().as_bytes(), FEED_URL, None).unwrap().rollout
        };
        let staged = serde_json::json!([[0, 10], [24, 25], [48, 50], [72, 100]]);
        // A feed from before staged releases offers the update to every copy.
        assert_eq!(Feed::parse(&feed("a", "b"), FEED_URL, None).unwrap().rollout.share(PUBLISHED), 100);
        // Every copy at once, as the release workflow writes it.
        assert_eq!(with(serde_json::json!([[0, 100]]), serde_json::json!(PUBLISHED)).share(PUBLISHED), 100);
        // A schedule in steps, by the release's age.
        let r = with(staged.clone(), serde_json::json!(PUBLISHED));
        for (age, share) in [(0, 10), (23 * HOUR, 10), (24 * HOUR, 25), (50 * HOUR, 50), (72 * HOUR, 100), (900 * HOUR, 100)] {
            assert_eq!(r.share(PUBLISHED + age), share, "{age}");
        }
        // A clock behind the publishing time counts from the first step.
        assert_eq!(r.share(PUBLISHED - 5 * HOUR), 10);
        // A schedule that starts later offers nothing before its first step.
        assert_eq!(with(serde_json::json!([[6, 20]]), serde_json::json!(PUBLISHED)).share(PUBLISHED + HOUR), 0);
        // A fixed share.
        assert_eq!(with(serde_json::json!(25), serde_json::Value::Null).share(PUBLISHED), 25);
        assert_eq!(with(serde_json::json!(250), serde_json::Value::Null).share(PUBLISHED), 100);
        // Anything malformed is a check that failed: the update is offered to nobody, and nobody
        // is told that there is none.
        for (odd, published) in [
            (serde_json::json!(-5), serde_json::json!(PUBLISHED)),
            (serde_json::json!(12.5), serde_json::json!(PUBLISHED)),
            (serde_json::json!("50"), serde_json::json!(PUBLISHED)),
            (serde_json::Value::Null, serde_json::json!(PUBLISHED)),
            (staged.clone(), serde_json::Value::Null),
            (staged.clone(), serde_json::json!("2026-11-01")),
            (serde_json::json!([]), serde_json::json!(PUBLISHED)),
            (serde_json::json!([[24, 25], [0, 10]]), serde_json::json!(PUBLISHED)),
            (serde_json::json!([[0, 50], [24, 25]]), serde_json::json!(PUBLISHED)),
            (serde_json::json!([[0, 101]]), serde_json::json!(PUBLISHED)),
            (serde_json::json!([[0, 10, 5]]), serde_json::json!(PUBLISHED)),
        ] {
            let mut v: serde_json::Value = serde_json::from_slice(&feed("a", "b")).unwrap();
            v["rollout"] = odd.clone();
            v["published"] = published;
            assert!(Feed::parse(v.to_string().as_bytes(), FEED_URL, None).is_err(), "{odd}");
        }
    }

    #[test]
    fn a_copy_draws_its_rollout_bucket_once_and_keeps_it() {
        let dir = temp("bucket");
        let first = Saved::bucket(&dir);
        assert!(first < 100);
        assert_eq!(Saved::load(&dir).bucket, Some(first));
        Saved::update(&dir, |s| s.skip = Some("0.11.0".into()));
        assert_eq!(Saved::bucket(&dir), first);
        // A bucket out of range is drawn again, never trusted.
        std::fs::write(dir.join("update.json"), r#"{"bucket": 250}"#).unwrap();
        assert_eq!(Saved::load(&dir).bucket, None);
        assert!(Saved::bucket(&dir) < 100);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_download_is_kept_only_when_it_matches_the_feed() {
        let curl = Command::new(tool("curl")).arg("--version").stdout(Stdio::null()).status();
        if !curl.is_ok_and(|s| s.success()) {
            eprintln!("curl unavailable; skipping");
            return;
        }
        let dir = temp("download");
        let source = dir.join("source.bin");
        std::fs::write(&source, b"the new version").unwrap();
        let (size, sha256) = sha256_file(&source).unwrap();
        let url = format!("file://{}", source.display());
        let asset = Asset { name: "new.bin".into(), url, sha256: sha256.clone(), size };
        let file = dir.join("new.bin");
        download(&asset, &file, "=file").unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), b"the new version");

        let _ = std::fs::remove_file(&file);
        let wrong = Asset { sha256: SUM.into(), ..asset };
        let refused = download(&wrong, &file, "=file").unwrap_err();
        assert!(refused.why == Why::Damaged && refused.detail.contains("SHA-256"));
        assert!(!file.exists() && !dir.join("new.bin.part").exists());
        let short = Asset { size: size + 1, sha256, ..wrong };
        assert!(download(&short, &file, "=file").is_err());
        assert!(!file.exists());
        // More than the feed says is damaged; a place that can't be written is the disk's fault.
        let long = Asset { size: size - 1, ..short.clone() };
        assert_eq!(download(&long, &file, "=file").unwrap_err().why, Why::Damaged);
        assert_eq!(download(&short, &dir.join("missing").join("new.bin"), "=file").unwrap_err().why, Why::Disk);
        assert_eq!([23, 63, 6, 28].map(|code| why_curl_failed(Some(code))), [Why::Disk, Why::Damaged, Why::Connection, Why::Connection]);
        // Only the protocols given.
        assert!(download(&short, &file, "=https").is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn sha256_matches_the_standards_examples_however_the_input_is_split() {
        let hex = |d: [u8; 32]| d.iter().map(|b| format!("{b:02x}")).collect::<String>();
        let digest = |parts: &[&[u8]]| {
            let mut h = Sha256::new();
            parts.iter().for_each(|p| h.update(p));
            hex(h.finish())
        };
        assert_eq!(digest(&[]), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(digest(&[b"abc"]), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        let two_blocks = b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq";
        assert_eq!(digest(&[two_blocks]), "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1");
        for at in 0..two_blocks.len() {
            let (a, b) = two_blocks.split_at(at);
            assert_eq!(digest(&[a, b]), "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1", "{at}");
        }
        let million = vec![b'a'; 1_000_000];
        assert_eq!(digest(&[&million]), "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0");
        assert_eq!(digest(&million.chunks(997).collect::<Vec<_>>()), "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0");
    }

    #[test]
    fn sha256_of_a_file() {
        let dir = temp("sha");
        let path = dir.join("abc");
        std::fs::write(&path, b"abc").unwrap();
        assert_eq!(sha256_file(&path).unwrap(), (3, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".to_owned()));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn powershell_gets_its_script_encoded() {
        // UTF-16LE "A" = 41 00; "AB" = 41 00 42 00.
        assert_eq!(encoded_command("A"), "QQA=");
        assert_eq!(encoded_command("AB"), "QQBCAA==");
        assert_eq!(encoded_command(""), "");
    }

    #[test]
    fn the_msi_upgrades_only_the_copies_it_installed_in_their_own_scope() {
        let pf = [PathBuf::from("/pf"), PathBuf::from("/pf64")];
        let local = Some(Path::new("/users/a/local"));
        assert_eq!(msi_scope(Path::new("/pf64/Facthory/Facthory Page/facthorypage.exe"), &pf, local), Some(true));
        assert_eq!(msi_scope(Path::new("/users/a/local/Programs/Facthory/Facthory Page/facthorypage.exe"), &pf, local), Some(false));
        // A portable zip, unpacked anywhere else, or beside Programs rather than under it.
        assert_eq!(msi_scope(Path::new("/users/a/Downloads/facthorypage/facthorypage.exe"), &pf, local), None);
        assert_eq!(msi_scope(Path::new("/users/a/local/ProgramsOld/facthorypage.exe"), &pf, local), None);
        assert_eq!(msi_scope(Path::new("/users/a/local/Programs/x.exe"), &pf, None), None);
    }

    #[test]
    fn the_installers_record_is_read_from_reg_query() {
        let out = "\r\nHKEY_CURRENT_USER\\Software\\Facthory Page\r\n    InstallDir    REG_SZ    C:\\Users\\a\\AppData\\Local\\Programs\\Facthory\\Facthory Page\\\r\n\r\n";
        assert_eq!(reg_value(out, "InstallDir").as_deref(), Some(r"C:\Users\a\AppData\Local\Programs\Facthory\Facthory Page\"));
        assert_eq!(reg_value("    InstallDir    REG_EXPAND_SZ    %LOCALAPPDATA%\\X\r\n", "InstallDir").as_deref(), Some(r"%LOCALAPPDATA%\X"));
        assert_eq!(reg_value("ERROR: The system was unable to find the specified registry key or value.\r\n", "InstallDir"), None);
        assert_eq!(reg_value("    InstallDirOld    REG_SZ    C:\\x\r\n", "InstallDir"), None);
    }

    #[test]
    fn the_new_version_waits_hidden_beside_the_old() {
        assert_eq!(staged_beside(Path::new("/Applications/Facthory Page.app")), Path::new("/Applications/.Facthory Page.app.update"));
        assert_eq!(staged_beside(Path::new("/home/a/Apps/facthorypage.AppImage")), Path::new("/home/a/Apps/.facthorypage.AppImage.update"));
    }

    #[cfg(unix)]
    #[test]
    fn an_appimage_update_takes_the_old_ones_place() {
        let dir = temp("appimage");
        let (target, file) = (dir.join("app.AppImage"), dir.join("downloaded"));
        std::fs::write(&target, b"old").unwrap();
        std::fs::write(&file, b"new").unwrap();
        let install = Method::AppImage(target.clone()).prepare(&file, &dir).unwrap();
        let staged = dir.join(".app.AppImage.update");
        assert_eq!(install, Install::AppImage { staged: staged.clone(), target: target.clone() });
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&staged).unwrap().permissions().mode() & 0o777, 0o755);
        finish(&install, Restart::No).unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"new");
        assert!(!staged.exists());
        let _ = std::fs::remove_dir_all(dir);
    }
}
