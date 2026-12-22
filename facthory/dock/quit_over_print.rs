//! The question a quit asks when a print job does not end (`last_window.rs`): part of the Facthory
//! patch set (`facthory/dock/`), not of upstream. Its words are here, in English and German: the
//! interface catalogs are upstream's.

use craft::ui::dialog::{DialogId, DialogResult, PromptChoice, StandardPrompt};

use super::host::{DialogHooks, Keyed, Settle, open_with};
use crate::WordApp;

/// The dialog's name.
pub(crate) const KEY: &str = "quitOverPrint";

/// Asks whether to quit while a print job is still being sent; once, while it is open.
pub(crate) fn open(app: &mut WordApp) {
    if app.dialog_host.open_dialogs().iter().any(|d| d.key.as_deref() == Some(KEY)) {
        return;
    }
    let german = crate::i18n::Lang::from_pref(&app.ui.language).code() == "de";
    let [title, text, quit, wait] = if german {
        [
            "Druckauftrag läuft noch",
            "Der Drucker antwortet nicht. Wenn Sie jetzt beenden, wird der Auftrag vielleicht nicht gedruckt.",
            "Trotzdem beenden",
            "Weiter warten",
        ]
    } else {
        ["The print job is still running", "The printer does not answer. If you quit now, the job may not be printed.", "Quit anyway", "Keep waiting"]
    };
    let prompt = StandardPrompt::custom(text).title(title).button(PromptChoice::Proceed, quit).button(PromptChoice::Cancel, wait);
    open_with(app, None, Keyed::new(KEY, prompt), DialogHooks { prepare: None, settle });
}

fn settle(app: &mut WordApp, _ctx: &egui::Context, id: DialogId) -> Settle {
    let Some(result) = app.dialog_host.take_by_id::<Keyed<StandardPrompt>>(id) else {
        return Settle::Keep;
    };
    if let DialogResult::Ok(answer) = result
        && matches!(answer.choice, PromptChoice::Proceed)
    {
        app.quit_over_print();
    }
    Settle::Done
}
