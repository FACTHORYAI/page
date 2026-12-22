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
