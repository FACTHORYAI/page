//! How the app ends when something it waits for never does: part of the Facthory patch set
//! (`facthory/dock/`), not of upstream.

use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use craft::print::spool::{Pending, Spool, SpoolBackend};

use super::Run;

/// A printer that never answers a job, nor its cancel.
#[derive(Default)]
struct Asleep(Mutex<Vec<mpsc::Sender<()>>>);

impl SpoolBackend for Asleep {
    fn printers(&self) -> Option<Vec<craft::print::Printer>> {
        None
    }

    fn prepare(&self, _pdf: Vec<u8>, _job: craft::print::Job) -> Pending {
        let (keep, wait) = mpsc::channel::<()>();
        self.0.lock().unwrap().push(keep);
        let run = move || {
            let _ = wait.recv();
            Ok(String::new())
        };
        Pending { cancel: Box::new(|| false), run: Box::new(run), waits_after_cancel: false }
    }
}

#[test]
fn a_print_job_that_hangs_does_not_keep_the_app_from_ending() {
    let mut run = Run::new();
    run.settle();
    let spool = Spool::with_backend(Arc::new(craft::host::ThreadJobs), Arc::new(Asleep::default()));
    let _receipt = spool.submit(Vec::new(), craft::print::Job::default());
    run.app.spool = spool;
    let begun = Instant::now();
    run.app.finish();
    let took = begun.elapsed();
    assert!(took >= Duration::from_secs(1), "the job had a chance to reach the printer: {took:?}");
    assert!(took < crate::facthory_update::END_LIMIT, "the app ends by itself, before the watch ends it: {took:?}");
}
