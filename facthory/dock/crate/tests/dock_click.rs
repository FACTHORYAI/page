//! The "reopen application" Apple event the Dock sends reaches the app, and so does Quit in the
//! application menu, which would end the process otherwise. Both are sent within this process, on
//! its main thread, so no app launches and nothing shows.

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
fn main() {
    use std::cell::Cell;
    use std::rc::Rc;

    // `cargo nextest` asks for the names of the tests first, and once more for the ignored ones.
    let asked = |flag: &str| std::env::args().any(|a| a == flag);
    if asked("--list") {
        if !asked("--ignored") {
            println!("the_dock_and_the_menu_reach_the_app: test");
        }
        return;
    }

    use facthory_dock::Dock;
    use objc2::msg_send;
    use objc2::rc::Retained;
    use objc2::{MainThreadMarker, MainThreadOnly, sel};
    use objc2_app_kit::{NSApplication, NSMenu, NSMenuItem};
    use objc2_foundation::{NSAppleEventDescriptor, ns_string};

    /// Sends this process the event a click on its Dock icon sends; whether something answered it.
    fn click() -> bool {
        let to = NSAppleEventDescriptor::currentProcessDescriptor();
        let (class, id) = (u32::from_be_bytes(*b"aevt"), u32::from_be_bytes(*b"rapp"));
        // SAFETY: the arguments are of the types Foundation declares: two four-character codes,
        // the target, kAutoGenerateReturnID and kAnyTransactionID.
        let event: Retained<NSAppleEventDescriptor> = unsafe {
            msg_send![
                objc2::class!(NSAppleEventDescriptor),
                appleEventWithEventClass: class,
                eventID: id,
                targetDescriptor: &*to,
                returnID: -1i16,
                transactionID: 0i32
            ]
        };
        // kAEWaitReply (3): an event without a handler is an error then.
        // SAFETY: the options are a plain bit set, the timeout is in seconds, and the error is not asked for.
        let reply: Option<Retained<NSAppleEventDescriptor>> = unsafe {
            msg_send![&*event, sendEventWithOptions: 3usize, timeout: 5.0f64, error: std::ptr::null_mut::<*mut objc2_foundation::NSError>()]
        };
        reply.is_some()
    }

    let woken = Rc::new(Cell::new(0));
    let dock = Dock::install({
        let woken = woken.clone();
        move || woken.set(woken.get() + 1)
    })
    .expect("the test runs on the main thread");
    assert!(!dock.take_click(), "nothing was clicked yet");

    assert!(click(), "the click is answered");
    assert_eq!(woken.get(), 1, "a click wakes the app");
    assert!(dock.take_click(), "the app learns of the click");
    assert!(!dock.take_click(), "once");

    // The menu winit makes: its Quit ends the process.
    let mtm = MainThreadMarker::new().expect("the test runs on the main thread");
    assert!(!dock.take_over_quit(), "there is no menu yet");
    let (menubar, menu, top) = (NSMenu::new(mtm), NSMenu::new(mtm), NSMenuItem::new(mtm));
    for (title, action) in [(ns_string!("Hide"), sel!(hide:)), (ns_string!("Quit"), sel!(terminate:))] {
        // SAFETY: both actions are NSApplication's.
        let item = unsafe { NSMenuItem::initWithTitle_action_keyEquivalent(NSMenuItem::alloc(mtm), title, Some(action), ns_string!("")) };
        menu.addItem(&item);
    }
    top.setSubmenu(Some(&menu));
    menubar.addItem(&top);
    NSApplication::sharedApplication(mtm).setMainMenu(Some(&menubar));
    assert!(dock.take_over_quit());
    assert!(!dock.take_over_quit(), "once: the item no longer ends the process");
    assert!(!dock.take_quit(), "nothing was chosen yet");
    menu.performActionForItemAtIndex(1);
    assert_eq!(woken.get(), 2, "Quit wakes the app");
    assert!(dock.take_quit(), "the app learns of it, and the process goes on");
    assert!(!dock.take_quit(), "once");
    assert!(!dock.fills_screen(), "no window is in full screen");

    drop(dock);
    click();
    assert_eq!(woken.get(), 2, "a dropped registration answers no more");
    println!("the Dock's click and the menu's Quit reach the app");
}

#[cfg(not(target_os = "macos"))]
fn main() {}
