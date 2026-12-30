//! A line that counts while a disk is read, for whoever is watching.

use std::io::Write as _;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

use midda_core::{Progress, words};

/// How often the line is written again.
const TICK: Duration = Duration::from_millis(200);

/// As much as the line ever takes: what is wiped when it is done with.
const WIDTH: usize = 72;

/// The line, until it is dropped.
pub struct Line {
    over: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Line {
    /// Counts `progress`, as `said` says it, on standard error when
    /// `attended`: in a log file or a scheduled task's output it would be one
    /// line written a thousand times over.
    pub fn of<P: Send + Sync + 'static>(progress: &Arc<P>, attended: bool, said: impl Fn(&P) -> String + Send + 'static) -> Self {
        let over = Arc::new(AtomicBool::new(false));
        let thread = attended
            .then(|| {
                let (progress, over) = (Arc::clone(progress), Arc::clone(&over));
                std::thread::Builder::new()
                    .name("midda-progress".into())
                    .spawn(move || {
                        while !over.load(Ordering::Relaxed) {
                            let _ = write!(std::io::stderr(), "\r{:<WIDTH$}", said(&progress));
                            std::thread::park_timeout(TICK);
                        }
                        let _ = write!(std::io::stderr(), "\r{:<WIDTH$}\r", "");
                    })
                    .ok()
            })
            .flatten();
        Self { over, thread }
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        self.over.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
            let _ = thread.join();
        }
    }
}

/// What a line of a scan or a deletion says now. The MFT reader reads its whole table before it
/// places an entry, so until then the number that moves is the records read,
/// said as that.
pub fn said(progress: &Progress, doing: &str) -> String {
    if progress.entries() == 0 && progress.records() > 0 {
        return format!("Reading the MFT: {} records", words::count(progress.records()));
    }
    format!("{doing}: {} entries, {}", words::count(progress.entries()), words::bytes(progress.bytes()))
}
