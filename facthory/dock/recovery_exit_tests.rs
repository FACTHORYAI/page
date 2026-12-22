//! The end of the app while the recovery worker hangs (a disk that does not answer): part of the
//! Facthory patch set (`facthory/dock/`), not of upstream.

use super::*;

#[test]
fn a_recovery_worker_that_hangs_does_not_keep_the_app_and_the_copies_stay() {
    let profile = Temp::new();
    let mut s = session(&profile.0);
    s.run("document.setText", &json!({"text": "Unsaved work"})).unwrap();
    save_now(&mut s);
    let kept = records(&profile.0);
    assert_eq!(kept.len(), 1);

    // From here on nobody answers: the channels of a worker that is stuck in its job.
    let (tx, _jobs) = mpsc::sync_channel(1);
    let (_events, rx) = mpsc::channel();
    let r = s.recovery.as_mut().unwrap();
    (r.tx, r.rx, r.busy) = (tx, rx, true);
    r.close("0123456789abcdef0123456789abcdef".into());

    let begun = Instant::now();
    s.finish_recovery();
    let took = begun.elapsed();
    assert!(took >= Duration::from_secs(4) && took < Duration::from_secs(8), "one wait in all, not one a record: {took:?}");
    assert_eq!(records(&profile.0), kept, "the copy of the unsaved work is still there");
    assert_eq!(read_snapshot(&Store::files(&profile.0.join(&kept[0])).unwrap()[0]).unwrap().document, s.doc);
}
