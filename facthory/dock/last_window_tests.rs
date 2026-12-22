//! The last window's close and the Dock's click ([`crate::last_window`]): part of the Facthory
//! patch set (`facthory/dock/`), not of upstream.

use craft::host::Wake;
use craft::platform::open::FileIntake;
use egui::{ViewportCommand, ViewportId};
use serde_json::json;

use super::{Rig, app, prompt, text};
use crate::{Services, WordApp};

/// A window with a clean document, in an app that stays when it closes, as on macOS.
fn staying(rig: &mut Rig) -> WordApp {
    let mut a = WordApp::new(facthorypage_engine::Session::new(facthorypage_doc::Document::new()), Services::default());
    a.keep_running_without_windows();
    rig.frames(&mut a, 3);
    assert_eq!(windows(rig, &a), 1);
    a
}

/// How many OS windows are open, none of them the root's.
fn windows(rig: &Rig, a: &WordApp) -> usize {
    let open = a.windows.viewports(&rig.ctx());
    assert!(!open.contains(&ViewportId::ROOT), "the root has no window");
    open.len()
}

fn press_the_red_button(rig: &mut Rig, a: &mut WordApp) {
    let window = a.active_viewport();
    assert_ne!(window, ViewportId::ROOT);
    rig.close(window);
}

/// Runs frames until the app settles; whether the app was let go (the root's close went through).
fn quits(rig: &mut Rig, a: &mut WordApp) -> bool {
    let mut quit = false;
    for _ in 0..8 {
        rig.frame(a);
        // The host's frame closes the root for a quit, as `logic_pass` does.
        if a.quit_requested {
            quit |= a.close_decision() == craft::ui::shell::embed::CloseDecision::Close;
        }
    }
    quit
}

#[test]
fn the_last_window_closes_the_app_stays_and_a_dock_click_opens_a_window() {
    let mut rig = Rig::windowless();
    let mut a = staying(&mut rig);
    press_the_red_button(&mut rig, &mut a);
    assert!(!quits(&mut rig, &mut a), "the app stays");
    assert!(a.without_window() && !a.has_document());
    assert_eq!(windows(&rig, &a), 0, "the window is gone");
    assert_eq!(rig.drawn, [ViewportId::ROOT], "only the root's logic goes on");

    a.show_a_window();
    rig.frames(&mut a, 3);
    assert_eq!(windows(&rig, &a), 1, "a click in the Dock opens a window");
    assert!(!a.without_window());
    assert!(a.ui.backstage && a.ui.backstage_page == "home", "on the Start screen");
    assert!(!quits(&mut rig, &mut a) && !a.without_window(), "and it stays open");

    // And again: closed and opened as often as the person likes.
    press_the_red_button(&mut rig, &mut a);
    assert!(!quits(&mut rig, &mut a));
    assert_eq!(windows(&rig, &a), 0);
    a.show_a_window();
    rig.frames(&mut a, 3);
    assert_eq!(windows(&rig, &a), 1);
}

#[test]
fn a_dock_click_right_after_the_close_still_leaves_a_window() {
    for frames in 1..5 {
        let mut rig = Rig::windowless();
        let mut a = staying(&mut rig);
        press_the_red_button(&mut rig, &mut a);
        rig.frames(&mut a, frames);
        a.show_a_window();
        assert!(!quits(&mut rig, &mut a), "after {frames} frames");
        // A click before the window has closed finds it closing; the next one opens another.
        a.show_a_window();
        assert!(!quits(&mut rig, &mut a), "after {frames} frames");
        assert_eq!(windows(&rig, &a), 1, "after {frames} frames");
    }
}

#[test]
fn a_dock_click_leaves_an_open_window_alone() {
    let mut rig = Rig::windowless();
    let mut a = app("Letter");
    a.keep_running_without_windows();
    rig.frames(&mut a, 3);
    a.show_a_window();
    rig.frames(&mut a, 3);
    assert_eq!((windows(&rig, &a), text(&a).as_str(), a.ui.backstage), (1, "Letter", false));
}

#[test]
fn the_last_window_asks_about_unsaved_changes_first() {
    let mut rig = Rig::windowless();
    let mut a = app("Unsaved");
    a.keep_running_without_windows();
    rig.frames(&mut a, 3);
    press_the_red_button(&mut rig, &mut a);
    assert!(!quits(&mut rig, &mut a));
    assert_eq!((windows(&rig, &a), prompt(&a).as_deref()), (1, Some("saveChanges")), "it asks, in its window");

    a.run("ui.saveChanges", json!({"answer": "cancel"})).unwrap();
    assert!(!quits(&mut rig, &mut a));
    assert_eq!((windows(&rig, &a), text(&a).as_str()), (1, "Unsaved"), "Cancel keeps it");

    press_the_red_button(&mut rig, &mut a);
    assert!(!quits(&mut rig, &mut a));
    a.run("ui.saveChanges", json!({"answer": "dontSave"})).unwrap();
    assert!(!quits(&mut rig, &mut a), "Don't Save closes the window, not the app");
    assert_eq!(windows(&rig, &a), 0);
    assert!(a.without_window() && !a.quit_requested);

    a.show_a_window();
    rig.frames(&mut a, 3);
    assert_eq!(windows(&rig, &a), 1);
    assert_ne!(text(&a), "Unsaved", "the document closed with its window");
}

#[test]
fn quit_ends_the_app_with_a_window_and_without_one() {
    let mut rig = Rig::windowless();
    let mut a = staying(&mut rig);
    assert!(a.quit());
    assert!(quits(&mut rig, &mut a), "with a window open");

    let mut rig = Rig::windowless();
    let mut a = staying(&mut rig);
    press_the_red_button(&mut rig, &mut a);
    assert!(!quits(&mut rig, &mut a));
    assert!(a.quit());
    assert!(quits(&mut rig, &mut a), "with none");
}

/// Quit over a prompt the red button opened, or after one that was cancelled, still quits.
#[test]
fn quit_after_the_red_button_asked_ends_the_app() {
    for cancelled in [false, true] {
        let mut rig = Rig::windowless();
        let mut a = app("Unsaved");
        a.keep_running_without_windows();
        rig.frames(&mut a, 3);
        press_the_red_button(&mut rig, &mut a);
        assert!(!quits(&mut rig, &mut a));
        if cancelled {
            a.run("ui.saveChanges", json!({"answer": "cancel"})).unwrap();
            assert!(!quits(&mut rig, &mut a));
        }
        assert!(!a.quit(), "it asks, or goes on asking");
        a.run("ui.saveChanges", json!({"answer": "dontSave"})).unwrap();
        assert!(quits(&mut rig, &mut a), "cancelled first: {cancelled}");
    }
}

#[test]
fn a_file_opened_from_the_finder_brings_its_window() {
    let (intake, sender) = FileIntake::new(Wake::none());
    let mut rig = Rig::windowless();
    let mut a =
        WordApp::new(facthorypage_engine::Session::new(facthorypage_doc::Document::new()), Services { intake: Some(intake), ..Services::default() });
    a.keep_running_without_windows();
    a.start_without_window();
    rig.frames(&mut a, 3);
    assert_eq!(windows(&rig, &a), 0, "started without a window, after an update");
    assert!(!quits(&mut rig, &mut a), "and it goes on");

    let dir = std::env::temp_dir().join(format!("facthory-last-window-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("Letter.txt");
    std::fs::write(&file, "From the Finder").unwrap();
    sender.open(vec![file]);
    rig.frames(&mut a, 4);
    assert_eq!((windows(&rig, &a), text(&a).as_str(), a.ui.backstage), (1, "From the Finder", false));
    let _ = std::fs::remove_dir_all(dir);
}

/// Windows and Linux: the last window's close quits, as upstream has it.
#[test]
fn elsewhere_the_last_window_quits_the_app() {
    let mut rig = Rig::windowless();
    let mut a = WordApp::new(facthorypage_engine::Session::new(facthorypage_doc::Document::new()), Services::default());
    rig.frames(&mut a, 3);
    press_the_red_button(&mut rig, &mut a);
    rig.frame(&mut a);
    assert!(rig.sent(ViewportId::ROOT, &ViewportCommand::Close), "the root is asked to close");
    assert_eq!(a.close_decision(), craft::ui::shell::embed::CloseDecision::Close);
    assert!(!a.without_window());
}

/// The red button asks about its document while another one is opened, and edited or not: the
/// close is that document's alone, and the other window stays with its work.
#[test]
fn the_red_button_closes_its_own_document_and_no_other_opened_meanwhile() {
    for (edited, answer) in [(true, "dontSave"), (false, "dontSave"), (true, "save"), (false, "save")] {
        let case = format!("the other document edited: {edited}, answer: {answer}");
        let (mut rig, mut a, file) = asked_about_a_file(edited, answer);
        let first = a.session.document_id();
        press_the_red_button(&mut rig, &mut a);
        assert!(!quits(&mut rig, &mut a));
        let second = open_another(&mut rig, &mut a, edited);
        answer_in_the_first(&mut rig, &mut a, first, answer);

        assert!(!quits(&mut rig, &mut a) && !a.quit_requested, "{case}: the app stays");
        assert!(!a.session.is_open(first), "{case}: the first document closed");
        assert!(a.session.is_open(second), "{case}: the other one did not");
        assert_eq!((windows(&rig, &a), a.without_window(), prompt(&a)), (1, false, None), "{case}");
        assert_eq!((text(&a).as_str(), a.session.dirty), (if edited { "Meanwhile" } else { "" }, edited), "{case}");
        assert_eq!(std::fs::read_to_string(&file.0).unwrap().contains("and more"), answer == "save", "{case}");

        // Its own close asks about it, or ends without a window.
        press_the_red_button(&mut rig, &mut a);
        assert!(!quits(&mut rig, &mut a));
        assert_eq!((a.without_window(), prompt(&a).as_deref()), (!edited, edited.then_some("saveChanges")), "{case}");
    }
}

/// Quit asks about a document that was opened and edited while it asked about another.
#[test]
fn quit_asks_about_a_document_edited_while_it_asked_about_another() {
    for (edited, answer) in [(true, "dontSave"), (false, "dontSave"), (true, "save"), (false, "save")] {
        let case = format!("the other document edited: {edited}, answer: {answer}");
        let (mut rig, mut a, _file) = asked_about_a_file(edited, answer);
        let first = a.session.document_id();
        assert!(!a.quit(), "{case}: it asks");
        assert!(!quits(&mut rig, &mut a));
        let second = open_another(&mut rig, &mut a, edited);
        answer_in_the_first(&mut rig, &mut a, first, answer);

        if !edited {
            assert!(quits(&mut rig, &mut a), "{case}: nothing else to ask about");
            continue;
        }
        assert!(!quits(&mut rig, &mut a) && !a.quit_requested, "{case}: it asks about the other one");
        assert_eq!((prompt(&a).as_deref(), a.session.document_id(), text(&a).as_str()), (Some("saveChanges"), second, "Meanwhile"), "{case}");
        a.run("ui.saveChanges", json!({"answer": "cancel"})).unwrap();
        assert!(!quits(&mut rig, &mut a) && a.session.is_open(second) && a.session.dirty, "{case}: Cancel keeps the app and the work");
        assert!(!a.quit());
        a.run("ui.saveChanges", json!({"answer": "dontSave"})).unwrap();
        assert!(quits(&mut rig, &mut a), "{case}");
    }
}

/// A file of the test's, removed at the end.
struct File(std::path::PathBuf);

impl Drop for File {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// An app that stays, its one document a file with unsaved changes.
fn asked_about_a_file(edited: bool, answer: &str) -> (Rig, WordApp, File) {
    let file = File(std::env::temp_dir().join(format!(
        "facthory-two-documents-{}-{edited}-{answer}-{:?}.txt",
        std::process::id(),
        std::thread::current().id()
    )));
    std::fs::write(&file.0, "First").unwrap();
    let mut rig = Rig::windowless();
    let mut a = WordApp::new(facthorypage_engine::Session::new(facthorypage_doc::Document::new()), Services::default());
    a.keep_running_without_windows();
    a.run("file.open", json!({"path": file.0})).unwrap();
    a.run("caret.docEnd", json!({})).unwrap();
    a.run("text.insert", json!({"text": " and more"})).unwrap();
    rig.frames(&mut a, 3);
    assert_eq!((windows(&rig, &a), a.session.dirty), (1, true));
    (rig, a, file)
}

/// Opens another document in a window of its own, as the Finder or an agent does.
fn open_another(rig: &mut Rig, a: &mut WordApp, edited: bool) -> u64 {
    a.run("file.new", json!({})).unwrap();
    if edited {
        a.run("text.insert", json!({"text": "Meanwhile"})).unwrap();
    }
    rig.frames(a, 3);
    assert_eq!(windows(rig, a), 2);
    a.session.document_id()
}

fn answer_in_the_first(rig: &mut Rig, a: &mut WordApp, first: u64, answer: &str) {
    let window = a.closing.as_ref().map(|c| (c.window, c.document)).unwrap();
    assert_eq!(window.1, first, "the question is still about the first document");
    a.run("ui.saveChanges", json!({"answer": answer})).unwrap();
    rig.frames(a, 2);
}

/// A printer that never answers: the job runs until the test ends.
struct Asleep(std::sync::Mutex<Vec<std::sync::mpsc::Sender<()>>>);

impl craft::print::spool::SpoolBackend for Asleep {
    fn chooses_printer(&self) -> bool {
        false
    }

    fn printers(&self) -> Option<Vec<craft::print::Printer>> {
        None
    }

    fn prepare(&self, _pdf: Vec<u8>, _job: craft::print::Job) -> craft::print::spool::Pending {
        let (keep, wait) = std::sync::mpsc::channel::<()>();
        self.0.lock().unwrap().push(keep);
        craft::print::spool::Pending {
            cancel: Box::new(|| false),
            run: Box::new(move || {
                let _ = wait.recv();
                Ok(String::new())
            }),
            waits_after_cancel: false,
        }
    }
}

/// A print job that never ends holds a quit for a while; then the person decides, in a window.
#[test]
fn a_print_job_that_hangs_does_not_refuse_the_quit_for_ever() {
    for (windowless, answer_quits) in [(false, true), (false, false), (true, true)] {
        let case = format!("without a window: {windowless}, the answer quits: {answer_quits}");
        let spool = craft::print::spool::Spool::with_backend(
            std::sync::Arc::new(craft::host::ThreadJobs),
            std::sync::Arc::new(Asleep(std::sync::Mutex::default())),
        );
        let mut rig = Rig::windowless();
        let mut a = WordApp::new(
            facthorypage_engine::Session::new(facthorypage_doc::Document::new()),
            Services { print: Some(spool), ..Services::default() },
        );
        a.keep_running_without_windows();
        rig.frames(&mut a, 3);
        a.run("ui.print", json!({})).unwrap();
        assert!(a.printing.busy());
        if windowless {
            press_the_red_button(&mut rig, &mut a);
            assert!(!quits(&mut rig, &mut a) && a.without_window(), "{case}: the job does not hold the window");
        }
        let asks = |a: &WordApp| a.dialog_host.open_dialogs().iter().any(|d| d.key.as_deref() == Some(crate::dialogs::quit_over_print::KEY));

        assert!(!a.quit(), "{case}: the job holds the quit");
        assert!(!quits(&mut rig, &mut a) && !asks(&a), "{case}: for now it is only told to wait");
        assert_eq!(windows(&rig, &a), 1, "{case}: in a window");
        a.print_job_is_old(crate::last_window::PRINT_LIMIT_MS + 1.0);
        rig.frame(&mut a);
        assert!(asks(&a) && !a.quit_requested, "{case}: it asks by itself");
        assert!(!a.quit() && asks(&a), "{case}: one question, however often it is asked to quit");
        assert_eq!(a.dialog_host.open_dialogs().len(), 1, "{case}");

        // Its buttons.
        if answer_quits {
            a.quit_over_print();
            assert!(quits(&mut rig, &mut a), "{case}: it quits over the job");
        } else {
            a.dialog_host.cancel_by_id(&rig.ctx(), a.dialog_host.open_dialogs()[0].id);
            assert!(!quits(&mut rig, &mut a) && !asks(&a) && a.printing.busy(), "{case}: it goes on waiting");
        }
    }
}

/// Started without a window after an update, the app offers what an earlier run left unsaved,
/// also when an agent's document opens the first window.
#[test]
fn recovered_documents_are_offered_after_a_start_without_a_window() {
    for by_an_agent in [true, false] {
        let root = std::env::temp_dir().join(format!("facthory-late-recovery-{}-{by_an_agent}", std::process::id()));
        let id = "0123456789abcdef0123456789abcdef";
        std::fs::create_dir_all(root.join(id)).unwrap();
        std::fs::write(
            root.join(id).join("snapshot-00000000000000000001.json"),
            serde_json::to_vec(&json!({
                "version": 1, "generation": 1, "info": {"id": id, "name": "Draft", "savedAt": "2026-10-11T10:42:00Z"},
                "document": facthorypage_doc::Document::from_text("Left unsaved")
            }))
            .unwrap(),
        )
        .unwrap();
        let mut rig = Rig::windowless();
        let mut a = WordApp::new(facthorypage_engine::Session::new(facthorypage_doc::Document::new()), Services::default());
        a.session.enable_recovery(root.clone(), std::sync::Arc::new(|| {})).unwrap();
        a.keep_running_without_windows();
        a.start_without_window();
        for _ in 0..500 {
            rig.frame(&mut a);
            if a.session.recovery_ready() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(a.session.recovery_ready() && a.without_window(), "the copies are read, and no window is open");

        if by_an_agent {
            a.run("file.new", json!({})).unwrap();
            a.run("text.insert", json!({"text": "An agent's"})).unwrap();
        } else {
            a.show_a_window();
            rig.frames(&mut a, 4);
            assert_eq!((a.ui.backstage, a.ui.backstage_page.as_str()), (true, "home"), "the Start screen first");
            a.run("file.new", json!({})).unwrap();
        }
        rig.frames(&mut a, 4);
        assert_eq!(windows(&rig, &a), 1);
        assert_eq!((a.ui.backstage, a.ui.backstage_page.as_str()), (true, "recover"), "by an agent: {by_an_agent}");
        a.ui.backstage = false;
        rig.frames(&mut a, 3);
        assert!(!a.ui.backstage, "once");
        let _ = std::fs::remove_dir_all(root);
    }
}

/// A title still being typed in the focused Alt Text field: the red button writes it into the
/// document and asks about it, as a quit does (upstream's
/// `quit_commits_the_focused_fields_draft_before_asking`).
#[test]
fn the_red_button_commits_the_focused_fields_draft_before_asking() {
    fn caption(a: &WordApp) -> Option<String> {
        let focus = &a.session.sel.focus;
        let (path, _, _) = focus.path.cell()?;
        a.session.doc.table(focus.story, &path)?.props.caption.clone()
    }
    // With another window open, the button is one of two windows'.
    for (quit, others) in [(false, 0), (true, 0), (false, 1)] {
        let mut rig = Rig::windowless();
        rig.ctx().enable_accesskit();
        let mut a = staying(&mut rig);
        if others == 1 {
            a.run("text.insert", json!({"text": "Another"})).unwrap();
            a.session.dirty = false;
            a.run("file.new", json!({})).unwrap();
            rig.frames(&mut a, 3);
        }
        a.run("insert.table", json!({"rows": 1, "cols": 1})).unwrap();
        a.session.dirty = false;
        a.session.view.alt_text_pane = true;
        let window = a.active_viewport();
        rig.focus(window);
        rig.frames(&mut a, 3);

        type_a_title(&mut rig, &mut a, window, "Prices");
        assert!(!a.session.dirty && caption(&a).is_none(), "the title is still a draft in the focused field");

        if quit {
            a.quit();
        } else {
            press_the_red_button(&mut rig, &mut a);
        }
        for _ in 0..8 {
            rig.frame(&mut a);
            // As the host's `logic_pass`: a quit closes the root.
            if a.quit_requested && !rig.closing.contains(&ViewportId::ROOT) {
                rig.close(ViewportId::ROOT);
            }
        }
        assert_eq!(
            prompt(&a).as_deref(),
            Some("saveChanges"),
            "quit: {quit}, others: {others}: it asks about the title; the title: {:?}",
            caption(&a)
        );
        assert_eq!((caption(&a).as_deref(), windows(&rig, &a)), (Some("Prices"), 1 + others), "quit: {quit}");
        assert!(!a.quit_requested && !a.without_window());
        a.run("ui.saveChanges", json!({"answer": "cancel"})).unwrap();
        rig.frames(&mut a, 3);
        assert_eq!((caption(&a).as_deref(), windows(&rig, &a), a.session.dirty), (Some("Prices"), 1 + others, true), "Cancel keeps it");
    }
}

/// Types `title` into the Alt Text pane's Title field of `window`, the active one, and leaves the
/// focus there.
fn type_a_title(rig: &mut Rig, a: &mut WordApp, window: ViewportId, title: &str) {
    use craft::ui::testing::access;

    // One frame for the field's place in the window's tree.
    rig.kit.root_info(rig.info(false));
    rig.kit.child_info(rig.info(true));
    craft::ui::shell::embed::before_input(&rig.kit.ctx, |out| a.frame_input(out));
    let out = rig.kit.frame(Vec::new(), Vec::new(), |ui| {
        a.logic(ui.ctx());
        a.ui(ui);
    });
    let field = out
        .trees
        .iter()
        .filter(|(viewport, _)| *viewport == window)
        .find_map(|(_, tree)| {
            let is_it =
                |key: &access::NodeKey| access::is_interactive(tree, *key) && access::name(tree, *key).is_some_and(|n| n.starts_with("Title:"));
            tree.keys().into_iter().find(is_it)
        })
        .expect("the Alt Text pane has a title field");
    let focus = egui::Event::AccessKitActionRequest(egui::accesskit::ActionRequest {
        action: egui::accesskit::Action::Focus,
        target_tree: egui::accesskit::TreeId::ROOT,
        target_node: egui::accesskit::NodeId(field.raw()),
        data: None,
    });
    for event in [focus, egui::Event::Text(title.into())] {
        rig.kit.send(window, vec![event]);
        rig.frames(a, 3);
    }
}

/// The active window's document gets a table and is saved; a title for it is typed, not yet written.
fn a_window_with_a_typed_title(rig: &mut Rig, a: &mut WordApp, title: &str) -> (ViewportId, u64) {
    a.run("insert.table", json!({"rows": 1, "cols": 1})).unwrap();
    a.session.dirty = false;
    a.session.view.alt_text_pane = true;
    let window = a.active_viewport();
    rig.focus(window);
    rig.frames(a, 3);
    type_a_title(rig, a, window, title);
    assert!(!a.session.dirty, "the title is still a draft");
    (window, a.session.document_id())
}

fn two_windows_with_typed_titles() -> (Rig, WordApp, [(ViewportId, u64); 2]) {
    let mut rig = Rig::windowless();
    rig.ctx().enable_accesskit();
    let mut a = staying(&mut rig);
    let first = a_window_with_a_typed_title(&mut rig, &mut a, "First title");
    a.run("file.new", json!({})).unwrap();
    rig.frames(&mut a, 3);
    let second = a_window_with_a_typed_title(&mut rig, &mut a, "Second title");
    assert_ne!(first.0, second.0);
    (rig, a, [first, second])
}

/// Two windows closed at once: each asks about the text typed in it, one after the other, also when
/// the first is kept.
#[test]
fn two_windows_closed_at_once_ask_one_after_the_other() {
    for first_answer in ["dontSave", "cancel"] {
        let (mut rig, mut a, [first, second]) = two_windows_with_typed_titles();
        rig.close(first.0);
        rig.close(second.0);
        rig.frames(&mut a, 8);
        assert_eq!((prompt(&a).as_deref(), a.session.document_id()), (Some("saveChanges"), first.1), "{first_answer}: the first asks");
        a.run("ui.saveChanges", json!({"answer": first_answer})).unwrap();
        rig.frames(&mut a, 8);
        assert_eq!(a.session.is_open(first.1), first_answer == "cancel");
        assert_eq!((prompt(&a).as_deref(), a.session.document_id()), (Some("saveChanges"), second.1), "{first_answer}: then the second");
        a.run("ui.saveChanges", json!({"answer": "cancel"})).unwrap();
        assert!(!quits(&mut rig, &mut a) && prompt(&a).is_none(), "nothing is left over");
        assert!(a.session.is_open(second.1) && !a.without_window());
    }
}

/// A dialog that opens in one window as another's close button is pressed refuses the close
/// of the root. The window's close goes on once the dialog is gone, and the next one still writes
/// the text typed in its window. (A dialog that is already open refuses the button itself.)
#[test]
fn a_close_that_a_dialog_in_another_window_refused_goes_on_after_it() {
    // Without text in a field the framework does not remember the close by itself.
    for typed in [true, false] {
        let mut rig = Rig::windowless();
        rig.ctx().enable_accesskit();
        let mut a = staying(&mut rig);
        let first = if typed {
            a_window_with_a_typed_title(&mut rig, &mut a, "First title")
        } else {
            a.run("text.insert", json!({"text": "First"})).unwrap();
            rig.frames(&mut a, 2);
            (a.active_viewport(), a.session.document_id())
        };
        a.run("file.new", json!({})).unwrap();
        rig.frames(&mut a, 3);
        let second = a_window_with_a_typed_title(&mut rig, &mut a, "Second title");

        // It opens in the frame that reports the button: the first window is drawn before it.
        let dialog = crate::dialogs::open(&mut a, "font", &json!({})).expect("the second window has a dialog");
        rig.close(first.0);
        rig.frames(&mut a, 40);
        assert!(a.closing.is_none() && a.session.is_open(first.1), "typed: {typed}: the dialog comes first");

        let ctx = rig.ctx();
        a.dialog_host.cancel_by_id(&ctx, dialog);
        rig.frames(&mut a, 45);
        assert_eq!((prompt(&a).as_deref(), a.session.document_id()), (Some("saveChanges"), first.1), "typed: {typed}: now it asks");
        a.run("ui.saveChanges", json!({"answer": "dontSave"})).unwrap();
        rig.frames(&mut a, 4);
        assert!(!a.session.is_open(first.1) && a.session.is_open(second.1));

        rig.close(second.0);
        rig.frames(&mut a, 8);
        assert_eq!((prompt(&a).as_deref(), a.session.document_id()), (Some("saveChanges"), second.1), "typed: {typed}: the next close asks as well");
    }
}
