//! Where midda keeps what it keeps: one answer for every door.
//!
//! The window and the command line are two ways into one midda. A deletion
//! made by either is in the one log, and what the reader keeps from one is
//! kept from the other - so where those files are is the core's to say, not a
//! path each door works out for itself.
//!
//! Two folders, both named by [`IDENTIFIER`]:
//!
//! - **data**, in the account's local application data: indexes, snapshots
//!   and the log of deletions. They are pictures of this machine's disk, not
//!   documents, and do not roam.
//! - **config**, in its roaming application data: the reader's own rules,
//!   which are what they want of any disk.

use std::path::{Path, PathBuf};

use crate::deletions::Log;

/// What the operating system knows midda by: the name of both folders, and
/// the identifier the window is built with (`tauri.conf.json`, which a test
/// in the window's crate holds to this).
pub const IDENTIFIER: &str = "com.lacodda.midda";

/// midda's own folders. Nothing is created by naming them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Home {
    data: PathBuf,
    config: PathBuf,
}

impl Home {
    /// This account's, when the system says where it keeps such things: an
    /// account with no profile has none.
    #[must_use]
    pub fn of_this_account() -> Option<Self> {
        let (local, roaming) = crate::shell::application_data()?;
        Some(Self {
            data: local.join(IDENTIFIER),
            config: roaming.join(IDENTIFIER),
        })
    }

    /// Folders given rather than asked for: what a test keeps its own in.
    #[must_use]
    pub const fn at(data: PathBuf, config: PathBuf) -> Self {
        Self { data, config }
    }

    /// Where the index of each folder opened is saved ([`crate::fresh::store`]).
    #[must_use]
    pub fn indexes(&self) -> PathBuf {
        self.data.join("index")
    }

    /// Where snapshots are kept, a folder per scanned folder
    /// ([`crate::snapshot`]).
    #[must_use]
    pub fn snapshots(&self) -> PathBuf {
        self.data.join("snapshots")
    }

    /// The log of what was deleted ([`crate::deletions`]).
    #[must_use]
    pub fn deletions(&self) -> Log {
        Log::at(self.data.join("deletions.jsonl"))
    }

    /// Where the reader's own rules files are ([`crate::rules::own`]).
    #[must_use]
    pub fn rules(&self) -> PathBuf {
        self.config.join("rules")
    }

    /// The folder of data, for who has to name it.
    #[must_use]
    pub fn data(&self) -> &Path {
        &self.data
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_is_under_the_two_folders_named_for_midda() {
        let home = Home::at(PathBuf::from("local"), PathBuf::from("roaming"));
        assert!(home.indexes().starts_with("local") && home.snapshots().starts_with("local"));
        assert!(home.deletions().path().starts_with("local"));
        assert!(home.rules().starts_with("roaming"), "rules roam with the reader");
    }

    #[cfg(windows)]
    #[test]
    fn this_account_has_both_folders_and_they_are_not_one() {
        let home = Home::of_this_account().expect("an account with a profile");
        assert!(home.data().is_absolute() && home.data().ends_with(IDENTIFIER));
        assert!(!home.rules().starts_with(home.data()));
    }
}
