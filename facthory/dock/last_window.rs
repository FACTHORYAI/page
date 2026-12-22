//! What happens when the last window closes: part of the Facthory patch set (`facthory/dock/`),
//! not of upstream.
//!
//! Upstream quits with its last window. On macOS an app stays in the Dock instead until it is
//! quit, and a click on its icon opens a window again; so does everything else that needs one: a
//! document opened from the Finder, a command of the application menu, a document an agent opens.
//! Windows and Linux keep upstream's way ([`WordApp::keep_running_without_windows`] is not
//! called there).
//!
//! The last window's close is its document's, as any other window's is (File › Close): it asks
//! about that document alone, and a document opened meanwhile keeps its own window. Once no
//! document is left, no window is: the root, which has no window of its own (`windowless_root`),
//! goes on running the app's logic.
//!
//! Two rules of a quit are here as well, on every system: it asks again about a document that was
//! edited while it asked about another, and a print job that never ends holds it for a while, not
//! for ever.

use craft::platform::clock::monotonic_ms;
use craft::ui::runtime::windows::{WindowAction, WindowHost, windowless_root};
use craft::ui::shell::embed::CloseDecision;
use egui::ViewportId;
use serde_json::json;

use crate::WordApp;

/// How long a quit waits for a print job before it asks whether to go on without it.
pub(crate) const PRINT_LIMIT_MS: f64 = 15_000.0;

/// The frames a close of the root may take until it is decided: the text of a field in a minimized
/// window needs a few. One that was refused is asked again after them.
const DECIDES_WITHIN: u8 = 30;

/// The state [`crate::windows::Windows`] keeps of its last window.
#[derive(Default)]
pub(crate) struct LastWindow {
    /// The app goes on without a window when the last one closes.
    keeps_app: bool,
    /// The windows whose close button was pressed, in that order. The root is asked to close for
    /// each: that writes text still being typed in a field into the document first.
    asked: Vec<u64>,
    /// The frames since the root was asked, until it decides.
    asking: Option<u8>,
    /// Then its document is closing or asked about.
    closing: bool,
    /// No window is open.
    none: bool,
    /// The app started without a window: the first one still offers recovered documents.
    fresh: bool,
    /// The document whose changes a quit discards, which stays open until the app ends, at that
    /// revision.
    discarded: Option<(u64, u64)>,
    /// Since when the running print job has been going, and whether a quit waits for it.
    printing: Option<f64>,
    quit_waits: bool,
}

impl WordApp {
    /// The app stays when its last window closes, as macOS apps do. Call it once, at start; only
    /// for a host whose root has no window and that calls [`WordApp::show_a_window`] when the
    /// Dock icon is clicked.
    pub fn keep_running_without_windows(&mut self) {
        self.windows.last.keeps_app = true;
    }

    /// Starts with no window, after an update that was installed while none was open.
    pub fn start_without_window(&mut self) {
        if self.windows.last.keeps_app {
            self.leave_without_window();
            self.windows.last.fresh = true;
        }
    }

    /// Whether the app runs with no window open, and so with no document.
    pub fn without_window(&self) -> bool {
        self.windows.last.none
    }

    /// Opens a window when none is: the Start screen, or a blank document where that screen is
    /// turned off. Does nothing while a window is open.
    pub fn show_a_window(&mut self) {
        if !self.windows.last.none {
            return;
        }
        self.a_window_returns();
        if !self.start_screen()
            && let Err(e) = self.run("file.new", json!({}))
        {
            log::warn!("a new window: {e}");
        }
    }

    fn a_window_returns(&mut self) {
        self.windows.last.none = false;
        self.windows.last_window_returns();
        if let Some(ctx) = &self.ctx {
            ctx.request_repaint();
        }
    }

    /// The last window's close button was pressed: whether the root may be asked to close, as
    /// [`WordApp::close_requested`] answers. Where the app stays it always is, which writes the text
    /// still being typed, and [`WordApp::last_window_decision`] closes the window's document alone.
    pub(crate) fn last_window_may_close(&mut self) -> bool {
        if !self.windows.last.keeps_app {
            return self.close_requested();
        }
        self.ask_for(self.windows.shown());
        true
    }

    fn ask_for(&mut self, window: u64) {
        if !self.windows.last.asked.contains(&window) {
            self.windows.last.asked.push(window);
        }
        self.windows.last.asking = Some(0);
    }

    /// The close button of `window`, one of several, was pressed. Upstream closes its document at
    /// once, without the text still being typed in a field; where the app stays, it takes the same
    /// way as the last window.
    pub(crate) fn close_one_window(&mut self, window: u64) {
        let Some(ctx) = self.ctx.clone().filter(windowless_root).filter(|_| self.windows.last.keeps_app) else {
            self.close_window(window);
            return;
        };
        if self.closing.as_ref().is_some_and(|c| c.window == window) {
            // It already asks.
            self.raise_closing();
            return;
        }
        // While another window asks, this one waits for its turn (`ask_the_root_again`).
        self.ask_for(window);
        self.raise_closing();
        WindowHost::of(&ctx).act(ViewportId::ROOT, WindowAction::Close);
    }

    /// Each frame: asks the root to close for a window that still waits, once nothing stands in its
    /// way any more: another window's question, or a dialog, which refuses every close of the root.
    fn ask_the_root_again(&mut self) {
        if self.windows.last.asked.is_empty() || self.closing.is_some() {
            self.windows.last.asking = None;
            return;
        }
        let Some(ctx) = self.ctx.clone() else { return };
        if let Some(frames) = self.windows.last.asking {
            // Not decided yet.
            self.windows.last.asking = (frames < DECIDES_WITHIN).then_some(frames + 1);
            ctx.request_repaint();
            return;
        }
        let windows: Vec<u64> = self.switch_windows_entries().into_iter().map(|(window, ..)| window).collect();
        if windows.into_iter().any(|w| self.window_dialog_host_mut(w).is_some_and(|host| host.shows_modal())) {
            return;
        }
        self.windows.last.asking = Some(0);
        WindowHost::of(&ctx).act(ViewportId::ROOT, WindowAction::Close);
    }

    /// The document of `window` closes, as with File › Close in it; [`WordApp::draws_no_window`]
    /// sees whether it was the last.
    fn close_asked_window(&mut self, window: u64) {
        if self.window_count() > 1 {
            self.close_window(window);
            return;
        }
        if self.windows.shown() != window {
            // It has closed meanwhile.
            return;
        }
        self.windows.last.closing = true;
        if self.has_document()
            && let Err(e) = self.run("file.close", json!({}))
        {
            log::warn!("closing the last window: {e}");
        }
    }

    /// The close of the last window was cancelled.
    pub(crate) fn last_window_stays(&mut self) {
        self.windows.last.closing = false;
        self.windows.last.discarded = None;
    }

    /// A quit while the last window's close asks about its document: that question goes, and the
    /// quit asks about every document.
    pub(crate) fn quit_takes_over(&mut self) {
        self.windows.last.asked.clear();
        self.windows.last.asking = None;
        if std::mem::take(&mut self.windows.last.closing) {
            self.cancel_closing();
        }
    }

    /// The answer to a close of the root that does not end the app, `None` for one that does. A
    /// root without a window is asked to close by a window's close button, by a quit
    /// (`quit_requested`), and by the framework once no document window is left, which is no
    /// reason to end where the app stays.
    pub(crate) fn last_window_decision(&mut self) -> Option<CloseDecision> {
        if !self.windows.last.asked.is_empty() {
            let window = self.windows.last.asked.remove(0);
            self.windows.last.asking = None;
            self.close_asked_window(window);
            return Some(CloseDecision::Hold);
        }
        (self.windows.last.keeps_app && !self.quit_requested).then_some(CloseDecision::Hold)
    }

    /// No document is open, and no window is.
    fn leave_without_window(&mut self) {
        self.windows.last.closing = false;
        self.recovery_seen = true;
        self.no_document = Some(self.session.document_id());
        self.session.release_untitled_name();
        self.ui.backstage = false;
        self.windows.last.none = true;
        log::info!("no window is open; the app stays in the Dock");
    }

    /// Whether this frame draws no window: from the one after the last document closed with its
    /// window, until a document is opened (by an agent) or a window is asked for.
    pub(crate) fn draws_no_window(&mut self) -> bool {
        self.ask_the_root_again();
        let nothing_open = !self.has_document() && self.session.documents().len() <= 1;
        // While the close asks, or saves, its operation goes on (`closing`).
        if self.windows.last.closing && self.closing.is_none() {
            self.windows.last.closing = false;
            if nothing_open {
                self.leave_without_window();
            }
        }
        if self.windows.last.none && !nothing_open {
            self.a_window_returns();
        }
        self.windows.last.none
    }

    /// The documents a quit still has to ask about: not the one it was just told to discard, which
    /// stays open until the app ends, unless it was edited since.
    pub(crate) fn unanswered_documents(&self) -> Vec<u64> {
        let mut documents = self.unsaved_documents();
        if let Some((discarded, revision)) = self.windows.last.discarded {
            let edited = discarded == self.session.document_id() && self.session.rev() != revision;
            documents.retain(|&d| d != discarded || edited);
        }
        documents
    }

    /// A quit discards the changes of the shown document, the only one open, which stays open.
    pub(crate) fn quit_discards_shown(&mut self) {
        self.windows.last.discarded = Some((self.session.document_id(), self.session.rev()));
    }

    /// Whether a print job holds the quit: for [`PRINT_LIMIT_MS`] at most, then the person decides.
    pub(crate) fn print_holds_quit(&mut self) -> bool {
        if !self.printing.busy() {
            return false;
        }
        // The message, or the question, needs a window.
        self.show_a_window();
        self.windows.last.quit_waits = true;
        self.status(tl!("Wait for the print job to finish submitting before closing."));
        self.watch_print_hold();
        true
    }

    /// Each frame: asks about a quit that has waited for a print job long enough.
    pub(crate) fn watch_print_hold(&mut self) {
        if !self.printing.busy() {
            (self.windows.last.printing, self.windows.last.quit_waits) = (None, false);
            return;
        }
        let since = *self.windows.last.printing.get_or_insert_with(monotonic_ms);
        if self.quit_requested {
            // What is edited while the quit waits is asked about once it goes on.
            self.quit_recheck = true;
            self.windows.last.quit_waits = true;
        }
        if !self.windows.last.quit_waits {
            return;
        }
        let left = since + PRINT_LIMIT_MS - monotonic_ms();
        if left <= 0.0 {
            self.windows.last.quit_waits = false;
            self.quit_requested = false;
            crate::dialogs::quit_over_print::open(self);
        } else if let Some(ctx) = &self.ctx {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(left / 1000.0));
        }
    }

    /// Quits without waiting for the print job. A job that has not reached the printer is
    /// cancelled as the app ends, and nothing more is heard of it.
    pub(crate) fn quit_over_print(&mut self) {
        let old = std::mem::take(&mut self.printing);
        self.printing.settings = old.settings;
        self.printing.printers = old.printers;
        self.quit();
    }

    /// Each frame: the first document after a start without a window offers what an earlier run
    /// left unsaved, also when it is an agent's. The Recover page needs a document to show over.
    pub(crate) fn offer_recovery_late(&mut self) {
        if !self.windows.last.fresh || self.windows.last.none || !self.has_document() || !self.session.recovery_ready() {
            return;
        }
        self.windows.last.fresh = false;
        if !self.session.recovery_documents().is_empty() {
            self.ui.backstage = true;
            self.ui.backstage_page = "recover".into();
        }
    }

    /// Tests: the running print job has been going for `ms` milliseconds.
    #[cfg(test)]
    pub(crate) fn print_job_is_old(&mut self, ms: f64) {
        self.windows.last.printing = Some(monotonic_ms() - ms);
    }
}
