//! Updates in Facthory Page: part of the Facthory patch set (`facthory/update/`), copied over
//! upstream's `updates_ui.rs` when the brand is applied. Upstream's update flow (`craft::update`)
//! checks and installs the upstream apps' releases, so it is not built in. The app updates itself
//! through `facthory_update` instead, which reads our releases' feed once a day and installs a new
//! version as the app quits. Help ▸ Check for Updates opens the latest release's page.
//!
//! The methods and functions below are the ones upstream's `updates_ui.rs` offers to `main.rs`,
//! `app.rs`, `app/frame.rs`, `app/commands.rs` and the tests; keep their names and signatures when
//! upstream's file changes.

use crate::WordApp;

const RELEASES: &str = "https://github.com/FACTHORYAI/page/releases/latest";

#[derive(Default)]
pub(crate) struct Runtime {
    /// Help ▸ Check for Updates was chosen; the next frame opens the releases page.
    open_releases: bool,
    /// How many times Help ▸ Check for Updates ran (upstream's tests count the answers of their stub).
    #[cfg(test)]
    pub(crate) stub_calls: std::sync::Arc<std::sync::atomic::AtomicUsize>,
}

impl WordApp {
    /// Upstream's switch for its check at start; `facthory_update` decides when to check.
    pub fn set_startup_update_check(&mut self, _on: bool) {}

    /// Upstream's switch for a process that still carries another program's AppImage variables;
    /// `facthory_update::disable` (called beside it in main.rs) is the one that turns updates off.
    pub fn disable_self_update(&mut self) {}

    /// Upstream's Nightly channel hands its updates to a launcher; there is no Nightly here.
    pub fn use_launcher_updates(&mut self) {}

    /// Upstream's tests answer every check with "up to date" so they do not ask the network; ours
    /// never asks one: Help ▸ Check for Updates opens the releases page.
    #[cfg(test)]
    pub(crate) fn stub_update_check(&mut self) {}

    /// Upstream starts the helper of a ready update here; `facthory_update::on_exit` installs ours.
    pub fn start_pending_update(&mut self) {}
}

pub(crate) fn check(app: &mut WordApp) {
    #[cfg(test)]
    app.updates_rt.stub_calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    app.updates_rt.open_releases = true;
}

pub(crate) fn tick(_app: &mut WordApp, _ctx: &egui::Context) {}

/// Once per frame, with the dialogs: opens the releases page after a check was chosen.
pub(crate) fn run(app: &mut WordApp) {
    if std::mem::take(&mut app.updates_rt.open_releases)
        && let Some(ctx) = &app.ctx
    {
        ctx.open_url(egui::OpenUrl::new_tab(RELEASES));
    }
}
