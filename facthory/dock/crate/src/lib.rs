//! The Dock's click on a running app (macOS): part of the Facthory patch set (`facthory/dock/`),
//! not of upstream.
//!
//! macOS tells a running app that its icon was clicked, or that it was opened again, with the
//! "reopen application" Apple event. winit's application delegate does not answer it, so an app
//! with no window open stays in the Dock and nothing happens on a click. [`Dock::install`]
//! answers the event: a minimized window comes back when no other is on screen, as AppKit does by
//! itself, and otherwise the click is kept for the app ([`Dock::take_click`]), which opens a
//! window if it has none.
//!
//! Two more things about the app as a whole are answered here, because they need AppKit as well:
//! - Quit in winit's own application menu ends the process at once, before the app can ask about
//!   unsaved work. [`Dock::take_over_quit`] points that item at this crate, and the app reads the
//!   request ([`Dock::take_quit`]). An app with a menu of its own needs neither.
//! - A window that is hidden in full screen leaves its black space behind.
//!   [`Dock::fills_screen`] says until when a window is in full screen or on its way out of it.
//!
//! The crate is empty on other systems.
#![cfg(target_os = "macos")]
#![allow(unsafe_code)]

use std::cell::Cell;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSApplication, NSMenu, NSMenuItem, NSWindowStyleMask};
use objc2_foundation::{NSAppleEventDescriptor, NSAppleEventManager, NSNotification, NSNotificationCenter, NSObject, NSObjectProtocol, ns_string};

/// `kCoreEventClass`, the class of the events every app answers.
const CORE_EVENT: u32 = u32::from_be_bytes(*b"aevt");
/// `kAEReopenApplication`: the Dock icon was clicked, or the running app was opened again.
const REOPEN: u32 = u32::from_be_bytes(*b"rapp");

/// What a click on the Dock icon does, by the windows the app has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Answer {
    /// Bring the minimized window back: no other window is on screen.
    Unminimize,
    /// Tell the app, which opens a window if it has none.
    Tell,
}

fn answer(on_screen: bool, minimized: bool) -> Answer {
    if minimized && !on_screen { Answer::Unminimize } else { Answer::Tell }
}

struct State {
    clicked: Cell<bool>,
    /// Quit was chosen in the application menu.
    quit: Cell<bool>,
    /// A window is on its way out of full screen.
    leaving: Cell<bool>,
    wake: Box<dyn Fn()>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements, the class has no `Drop`, and its state is
    // used on the main thread alone, which `MainThreadOnly` enforces.
    #[unsafe(super = NSObject)]
    #[name = "FacthoryDockHandler"]
    #[thread_kind = MainThreadOnly]
    #[ivars = State]
    struct Handler;

    // SAFETY: NSObjectProtocol has no safety requirements.
    unsafe impl NSObjectProtocol for Handler {}

    impl Handler {
        // SAFETY: a notification's selector takes the notification and returns nothing.
        #[unsafe(method(launching:))]
        fn launching(&self, _: &NSNotification) {
            self.register();
        }

        // SAFETY: an Apple event's selector takes the event and its reply and returns nothing.
        #[unsafe(method(reopen:withReply:))]
        fn reopen(&self, _: &NSAppleEventDescriptor, _: &NSAppleEventDescriptor) {
            let app = NSApplication::sharedApplication(self.mtm());
            let windows = app.windows();
            let minimized = windows.iter().find(|w| w.isMiniaturized());
            match (answer(windows.iter().any(|w| w.isVisible()), minimized.is_some()), minimized) {
                (Answer::Unminimize, Some(window)) => window.deminiaturize(None),
                _ => {
                    self.ivars().clicked.set(true);
                    (self.ivars().wake)();
                }
            }
        }

        // SAFETY: a menu item's action takes its sender and returns nothing.
        #[unsafe(method(quit:))]
        fn quit(&self, _: Option<&AnyObject>) {
            self.ivars().quit.set(true);
            (self.ivars().wake)();
        }

        // SAFETY: a notification's selector takes the notification and returns nothing.
        #[unsafe(method(leavesFullScreen:))]
        fn leaves_full_screen(&self, _: &NSNotification) {
            self.ivars().leaving.set(true);
        }

        // SAFETY: a notification's selector takes the notification and returns nothing.
        #[unsafe(method(leftFullScreen:))]
        fn left_full_screen(&self, _: &NSNotification) {
            self.ivars().leaving.set(false);
            (self.ivars().wake)();
        }
    }
);

/// The item of the application menu that ends the process, if `menubar` has one.
fn quit_item(menubar: &NSMenu) -> Option<Retained<NSMenuItem>> {
    let menu = menubar.itemArray().iter().next()?.submenu()?;
    menu.itemArray().iter().find(|item| item.action() == Some(sel!(terminate:)))
}

impl Handler {
    fn register(&self) {
        let manager = NSAppleEventManager::sharedAppleEventManager();
        // SAFETY: `reopen:withReply:` has the signature the manager calls, and the event's class
        // and id are four-character codes (`u32`). The manager does not keep the handler alive:
        // `Dock` does, and takes the registration back before it releases it.
        unsafe {
            let _: () =
                msg_send![&*manager, setEventHandler: self, andSelector: sel!(reopen:withReply:), forEventClass: CORE_EVENT, andEventID: REOPEN];
        }
    }
}

/// The registration for the Dock's clicks; keep it until the event loop has returned.
pub struct Dock(Retained<Handler>);

impl Dock {
    /// Answers the Dock's clicks from now on; `wake` makes the app look at [`Dock::take_click`].
    /// Call it on the main thread before the event loop starts; `None` on any other thread.
    pub fn install(wake: impl Fn() + 'static) -> Option<Dock> {
        let mtm = MainThreadMarker::new()?;
        let handler = Handler::alloc(mtm).set_ivars(State {
            clicked: Cell::new(false),
            quit: Cell::new(false),
            leaving: Cell::new(false),
            wake: Box::new(wake),
        });
        // SAFETY: `init` is NSObject's, and the class's own state is set.
        let handler: Retained<Handler> = unsafe { msg_send![super(handler), init] };
        // AppKit registers its own answers while the app launches, so ours is registered again
        // before and after that ends.
        for (name, selector) in [
            (ns_string!("NSApplicationWillFinishLaunchingNotification"), sel!(launching:)),
            (ns_string!("NSApplicationDidFinishLaunchingNotification"), sel!(launching:)),
            (ns_string!("NSWindowWillExitFullScreenNotification"), sel!(leavesFullScreen:)),
            (ns_string!("NSWindowDidExitFullScreenNotification"), sel!(leftFullScreen:)),
        ] {
            // SAFETY: the selector takes a notification; `Dock` removes the observer before the
            // handler goes.
            unsafe {
                NSNotificationCenter::defaultCenter().addObserver_selector_name_object(&handler, selector, Some(name), None);
            }
        }
        handler.register();
        Some(Dock(handler))
    }

    /// Whether the Dock icon was clicked since the last call.
    pub fn take_click(&self) -> bool {
        self.0.ivars().clicked.take()
    }

    /// Points Quit in winit's application menu at the app, so that it can ask about unsaved work
    /// first ([`Dock::take_quit`]). winit makes that menu while the app launches: call this in each
    /// frame, from the first; it does nothing once it is done. Whether the item is the app's now.
    pub fn take_over_quit(&self) -> bool {
        let app = NSApplication::sharedApplication(self.0.mtm());
        let Some(item) = app.mainMenu().and_then(|menubar| quit_item(&menubar)) else { return false };
        // SAFETY: `quit:` is a method of the handler with an action's signature. The item does not
        // keep its target alive: `Dock` does, for as long as the event loop runs.
        unsafe {
            item.setTarget(Some(&self.0));
            item.setAction(Some(sel!(quit:)));
        }
        true
    }

    /// Whether Quit was chosen in the application menu since the last call.
    pub fn take_quit(&self) -> bool {
        self.0.ivars().quit.take()
    }

    /// Brings the app to the front with its windows, hidden and minimized ones too, for a question
    /// that has to be seen. egui's focus command skips those.
    pub fn bring_forward(&self) {
        let app = NSApplication::sharedApplication(self.0.mtm());
        app.unhide(None);
        for window in app.windows().iter().filter(|w| w.isMiniaturized()) {
            window.deminiaturize(None);
        }
        #[allow(deprecated)] // `activate` needs macOS 14; this works on every supported version.
        app.activateIgnoringOtherApps(true);
    }

    /// Whether a window of the app is in full screen, or still leaving it.
    pub fn fills_screen(&self) -> bool {
        let app = NSApplication::sharedApplication(self.0.mtm());
        self.0.ivars().leaving.get() || app.windows().iter().any(|w| w.styleMask().contains(NSWindowStyleMask::FullScreen))
    }
}

impl Drop for Dock {
    fn drop(&mut self) {
        // SAFETY: the handler is the observer `install` added.
        unsafe { NSNotificationCenter::defaultCenter().removeObserver(&self.0) };
        let manager = NSAppleEventManager::sharedAppleEventManager();
        // SAFETY: both codes are `u32`, as the method takes them.
        unsafe {
            let _: () = msg_send![&*manager, removeEventHandlerForEventClass: CORE_EVENT, andEventID: REOPEN];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Answer, answer};

    #[test]
    fn a_click_brings_back_a_minimized_window_only_when_no_other_is_on_screen() {
        assert_eq!(answer(false, true), Answer::Unminimize);
        assert_eq!(answer(true, true), Answer::Tell);
        assert_eq!(answer(true, false), Answer::Tell);
        assert_eq!(answer(false, false), Answer::Tell, "no window at all: the app opens one");
    }
}
