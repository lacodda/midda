//! The drives on the first screen.

use midda_core::volumes::{self, Volume};

/// Every volume this machine can scan.
///
/// Run off the window's thread (`async` in the attribute): a synchronous Tauri
/// command runs on the thread that owns the window, and asking a disconnected
/// network drive how full it is can take seconds. On that thread the splash
/// the window opens on stopped sweeping for as long as the drive took, which
/// is the frozen window the splash exists to prevent.
#[tauri::command(async)]
pub fn list_volumes() -> Vec<Volume> {
    volumes::list()
}
