//! Ctrl+C: stop after the file in hand, and say what was done.
//!
//! The system's own answer ends the process where it stands. For a scan that
//! is fine; a deletion would be cut off with a folder half gone and no line
//! in the log of what it was. The first Ctrl+C asks the work to stop, which
//! it does between two files; the second, from somebody who will not wait, is
//! the system's.

use std::sync::{Arc, Mutex, Once, PoisonError};

use midda_core::Progress;
use midda_core::duplicates::Searching;

/// Work that stops when it is asked to.
pub trait Stops: Send + Sync {
    fn stop(&self);
    fn stopped(&self) -> bool;
}

impl Stops for Progress {
    fn stop(&self) {
        self.cancel();
    }

    fn stopped(&self) -> bool {
        self.cancelled()
    }
}

impl Stops for Searching {
    fn stop(&self) {
        self.cancel();
    }

    fn stopped(&self) -> bool {
        self.cancelled()
    }
}

/// The work to stop: the latest begun. A cleaning reads the folder first and
/// deletes after, and what Ctrl+C stops is the one it is at.
struct Running(Mutex<Option<Arc<dyn Stops>>>);

static RUNNING: Running = Running(Mutex::new(None));

/// Has Ctrl+C stop `work` from now on, rather than what it would have before.
pub fn stops<W: Stops + 'static>(work: &Arc<W>) {
    static LISTENING: Once = Once::new();
    RUNNING.begin(Arc::clone(work) as Arc<dyn Stops>);
    LISTENING.call_once(imp::listen);
}

impl Running {
    fn begin(&self, work: Arc<dyn Stops>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(work);
    }

    /// What Ctrl+C does: whether there was something to stop that was not
    /// told to already, and so the press is answered here.
    #[cfg_attr(not(windows), allow(dead_code, reason = "only Windows' console is listened to"))]
    fn pressed(&self) -> bool {
        match &*self.0.lock().unwrap_or_else(PoisonError::into_inner) {
            Some(work) if !work.stopped() => {
                work.stop();
                true
            }
            _ => false,
        }
    }
}

#[cfg(windows)]
mod imp {
    use windows_sys::Win32::System::Console::{CTRL_BREAK_EVENT, CTRL_C_EVENT, SetConsoleCtrlHandler};
    use windows_sys::core::BOOL;

    /// Called by the system on a thread of its own, where taking a lock is
    /// as safe as anywhere.
    extern "system" fn handle(event: u32) -> BOOL {
        BOOL::from(matches!(event, CTRL_C_EVENT | CTRL_BREAK_EVENT) && super::RUNNING.pressed())
    }

    pub(super) fn listen() {
        // SAFETY: `handle` is a function of the signature asked for and lives
        // as long as the process. When the call fails Ctrl+C does what it
        // always did.
        #[allow(unsafe_code, reason = "hearing Ctrl+C is not exposed by std")]
        unsafe {
            SetConsoleCtrlHandler(Some(handle), 1);
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub(super) const fn listen() {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_press_stops_the_work_at_hand_and_the_second_the_process() {
        let running = Running(Mutex::new(None));
        assert!(!running.pressed(), "nothing to stop: the system's answer");

        let (reading, deleting) = (Progress::new(), Progress::new());
        running.begin(Arc::clone(&reading) as Arc<dyn Stops>);
        running.begin(Arc::clone(&deleting) as Arc<dyn Stops>);
        assert!(running.pressed(), "answered here: the work stops between two files");
        assert!(deleting.cancelled(), "what is being done now stops");
        assert!(!reading.cancelled(), "not what was done before it");
        assert!(!running.pressed(), "the system's answer, which ends the process");
    }
}
