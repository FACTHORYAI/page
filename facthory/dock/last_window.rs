//! What happens when the last window closes: part of the Facthory patch set (`facthory/dock/`),
//! not of upstream.
//!
//! Upstream quits with its last window. On macOS an app stays in the Dock instead until it is
//! quit, and a click on its icon opens a window again; so does everything else that needs one: a
//! document opened from the Finder, a command of the application menu, a document an agent opens.
//! Windows and Linux keep upstream's way ([`WordApp::keep_running_without_windows`] is not
//! called there).
//!
//! The last window's close asks about unsaved changes as a quit does, through the same close
//! decision, which then closes the documents and answers "stay": the root, which has no window of
//! its own (`windowless_root`), goes on running the app's logic.

use craft::ui::shell::embed::CloseDecision;
use serde_json::json;

use crate::WordApp;

/// The state [`crate::windows::Windows`] keeps of its last window.
#[derive(Default)]
pub(crate) struct LastWindow {
    /// The app goes on without a window when the last one closes.
    keeps_app: bool,
    /// The last window's close button was pressed, and its documents are being asked about.
    closing: bool,
    /// No window is open.
    none: bool,
    /// The app started without a window: the first one still offers recovered documents.
    fresh: bool,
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
        if !std::mem::take(&mut self.windows.last.none) {
            return;
        }
        self.windows.last_window_returns();
        if !self.start_screen()
            && let Err(e) = self.run("file.new", json!({}))
        {
            log::warn!("a new window: {e}");
        }
        if std::mem::take(&mut self.windows.last.fresh) {
            self.recovery_seen = false;
        }
        if let Some(ctx) = &self.ctx {
            ctx.request_repaint();
        }
    }

    /// The last window's close button was pressed: whether the root may be asked to close, as
    /// [`WordApp::close_requested`] answers. Where the app stays, that close ends with the window.
    pub(crate) fn last_window_may_close(&mut self) -> bool {
        self.windows.last.closing = self.windows.last.keeps_app;
        let may = self.close_requested();
        if !may && self.closing.is_none() {
            self.last_window_stays();
        }
        may
    }

    /// The close of the last window was cancelled, or a quit takes its place.
    pub(crate) fn last_window_stays(&mut self) {
        self.windows.last.closing = false;
    }

    /// The answer to a close of the root that ends with the last window, `None` for one that ends
    /// the app. A root without a window is asked to close by the last window's close, by a quit
    /// (`quit_requested`), and by the framework once no document window is left, which is no
    /// reason to end here.
    pub(crate) fn last_window_decision(&mut self) -> Option<CloseDecision> {
        if !self.windows.last.keeps_app {
            return None;
        }
        if !self.windows.last.closing {
            return (!self.quit_requested).then_some(CloseDecision::Hold);
        }
        if self.close_requested() {
            self.leave_without_window();
        } else if self.closing.is_none() {
            self.last_window_stays();
        }
        Some(CloseDecision::Hold)
    }

    /// Every document is answered for: they close, and no window is left.
    fn leave_without_window(&mut self) {
        self.last_window_stays();
        self.quit_requested = false;
        self.quit_recheck = false;
        let shown = self.session.document_id();
        for id in self.session.documents().into_iter().map(|d| d.id).filter(|&id| id != shown) {
            if let Err(e) = self.session.close_document(id) {
                log::warn!("closing document {id}: {e}");
            }
        }
        if self.has_document()
            && let Err(e) = self.close_shown_document()
        {
            log::warn!("closing document {shown}: {e}");
        }
        self.recovery_seen = true;
        self.no_document = Some(self.session.document_id());
        self.session.release_untitled_name();
        self.ui.backstage = false;
        self.windows.last.none = true;
        log::info!("no window is open; the app stays in the Dock");
    }

    /// Whether this frame draws no window. A document opened meanwhile (by an agent) brings the
    /// window back.
    pub(crate) fn draws_no_window(&mut self) -> bool {
        if self.windows.last.none && (self.has_document() || self.session.documents().len() > 1) {
            self.windows.last.none = false;
            self.windows.last_window_returns();
        }
        self.windows.last.none
    }
}
