//! Updates in Facthory Page: part of the Facthory patch set (`facthory/update/`), copied over
//! upstream's `updates_ui.rs` when the brand is applied. Upstream's update flow (`craft::update`)
//! checks and installs the upstream apps' releases, so it is not built in. The app updates itself
//! through `facthory_update` instead, which reads our releases' feed at start and once a day and
//! installs a new version as the app quits. It lives in the app (`main.rs`), which hands it over as
//! an [`Updater`]: Help ▸ Check for Updates asks it, and the window in use shows its notice.
//!
//! The methods and functions below are the ones upstream's `updates_ui.rs` offers to `main.rs`,
//! `app.rs`, `app/frame.rs`, `app/commands.rs` and the tests; keep their names and signatures when
//! upstream's file changes.

use crate::WordApp;

const RELEASES: &str = "https://github.com/FACTHORYAI/page/releases/latest";

/// The app's updater, as the interface uses it.
#[derive(Clone, Copy)]
pub struct Updater {
    /// Checks for an update now, and shows how it goes.
    pub check: fn(),
    /// Draws the notice of an update in the window being drawn, in German or in English. The last
    /// argument says that the app is quitting or asks about unsaved documents. True when the app is
    /// to quit, to install the update and start again.
    pub notice: fn(&egui::Context, bool, bool) -> bool,
}

#[derive(Default)]
pub(crate) struct Runtime {
    /// None in a build without the updater: Check for Updates opens the releases page.
    updater: Option<Updater>,
    /// Help ▸ Check for Updates was chosen without an updater; the next frame opens the page.
    open_releases: bool,
    /// How many times Help ▸ Check for Updates ran (upstream's tests count the answers of their stub).
    #[cfg(test)]
    pub(crate) stub_calls: std::sync::Arc<std::sync::atomic::AtomicUsize>,
}

impl WordApp {
    /// Hands over the app's updater.
    pub fn set_updater(&mut self, updater: Updater) {
        self.updates_rt.updater = Some(updater);
    }

    /// Upstream's switch for its check at start; `facthory_update` decides when to check.
    pub fn set_startup_update_check(&mut self, _on: bool) {}

    /// Upstream's switch for a process that still carries another program's AppImage variables;
    /// `facthory_update::disable` (called beside it in main.rs) is the one that turns updates off.
    pub fn disable_self_update(&mut self) {}

    /// Upstream's Nightly channel hands its updates to a launcher; there is no Nightly here.
    pub fn use_launcher_updates(&mut self) {}

    /// Upstream's tests answer every check with "up to date" so they do not ask the network; ours
    /// have no updater, which never asks one.
    #[cfg(test)]
    pub(crate) fn stub_update_check(&mut self) {}

    /// Upstream starts the helper of a ready update here; `facthory_update::on_exit` installs ours.
    pub fn start_pending_update(&mut self) {}
}

pub(crate) fn check(app: &mut WordApp) {
    #[cfg(test)]
    app.updates_rt.stub_calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    match app.updates_rt.updater {
        Some(updater) => (updater.check)(),
        None => app.updates_rt.open_releases = true,
    }
}

pub(crate) fn tick(_app: &mut WordApp, _ctx: &egui::Context) {}

/// Once per frame and window, with the dialogs: the update's notice in the window in use, or the
/// releases page after a check was chosen without an updater.
pub(crate) fn run(app: &mut WordApp) {
    let Some(ctx) = app.ctx.clone() else { return };
    if std::mem::take(&mut app.updates_rt.open_releases) {
        ctx.open_url(egui::OpenUrl::new_tab(RELEASES));
    }
    if let Some(updater) = app.updates_rt.updater
        && app.windows.active().is_none_or(|key| key == app.windows.shown())
    {
        let german = crate::i18n::Lang::from_pref(&app.ui.language).code() == "de";
        let quitting = app.quit_requested || app.closing.is_some();
        if (updater.notice)(&ctx, german, quitting) {
            app.quit();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Updater;
    use crate::{Services, WordApp};

    /// Check for Updates asks the updater, and "Restart to update" in its notice quits the app.
    #[test]
    fn check_for_updates_asks_the_updater_and_its_notice_quits_the_app() {
        use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
        static CHECKS: AtomicUsize = AtomicUsize::new(0);

        let session = facthorypage_engine::Session::new(facthorypage_doc::Document::new());
        let mut app = WordApp::new(session, Services::default());
        app.set_updater(Updater {
            check: || {
                CHECKS.fetch_add(1, SeqCst);
            },
            notice: |_, german, _| german,
        });
        app.run("help.checkForUpdates", serde_json::json!({})).unwrap();
        assert_eq!(CHECKS.load(SeqCst), 1);

        let ctx = egui::Context::default();
        app.ctx = Some(ctx.clone());
        for (language, quits) in [("en", false), ("de", true)] {
            app.ui.language = language.into();
            let mut out = ctx.run_ui(egui::RawInput::default(), |_| super::run(&mut app));
            out.textures_delta.clear(); // not painted
            assert_eq!(app.quit_requested, quits, "the notice speaks the interface's language");
        }
    }
}
