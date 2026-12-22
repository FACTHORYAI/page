//! The "reopen application" Apple event the Dock sends reaches the app. The event is sent within
//! this process, on its main thread, so no app launches and nothing shows.

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
fn main() {
    use std::cell::Cell;
    use std::rc::Rc;

    use facthory_dock::Dock;
    use objc2::msg_send;
    use objc2::rc::Retained;
    use objc2_foundation::NSAppleEventDescriptor;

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

    drop(dock);
    click();
    assert_eq!(woken.get(), 1, "a dropped registration answers no more");
    println!("the Dock's click reaches the app");
}

#[cfg(not(target_os = "macos"))]
fn main() {}
