//! What the window opens as it was left.
//!
//! The size it shows and the folder it had open; where it stood and how large
//! it was is the window-state plugin's. A file of midda's own rather than the
//! WebView's storage, because there are two of those: an elevated window has
//! a WebView folder apart from the ordinary one's ([`crate::elevate`]), and
//! "accelerate" is not a reason to forget.

use std::path::{Path, PathBuf};

use midda_core::SizeBasis;
use midda_core::export;
use midda_core::fresh::store;
use midda_core::home::Home;
use midda_core::platform::epoch_millis;
use serde::{Deserialize, Serialize};

/// What the reader chose, kept from one window to the next. A file that does
/// not read, or an older one that lacks a choice, is midda as it comes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// Which of the two sizes is shown.
    pub basis: SizeBasis,
}

impl Settings {
    fn read(file: &Path) -> Self {
        std::fs::read(file)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    fn write(self, file: &Path) -> std::io::Result<()> {
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        export::put(export::json(&self).as_bytes(), file)
    }
}

/// Where it is kept, and where the pictures of the folders opened are.
pub struct Memory {
    file: PathBuf,
    indexes: PathBuf,
}

impl Memory {
    pub fn new(home: &Home) -> Self {
        Self {
            file: home.data().join("window.json"),
            indexes: home.indexes(),
        }
    }
}

/// The folder last open, for the first screen to offer again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LastFolder {
    pub path: String,
    /// When its picture was saved.
    pub at: Option<i64>,
}

/// What the window starts from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Remembered {
    pub settings: Settings,
    pub last: Option<LastFolder>,
}

/// What the window was left as.
#[tauri::command(async)]
pub fn remembered(memory: tauri::State<'_, Memory>) -> Remembered {
    Remembered {
        settings: Settings::read(&memory.file),
        last: last_folder(&memory.indexes),
    }
}

/// Keeps what the reader chose.
///
/// # Errors
///
/// When the file cannot be written.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value, reason = "a Tauri command takes its state by value")]
pub fn remember(settings: Settings, memory: tauri::State<'_, Memory>) -> Result<(), String> {
    settings.write(&memory.file).map_err(|error| error.to_string())
}

/// The folder open last, by the pictures the window saves of each: the newest
/// one's, unless it is a drive, which is on the first screen anyway, or is not
/// there any more.
fn last_folder(indexes: &Path) -> Option<LastFolder> {
    let last = store::list(indexes).into_iter().max_by_key(|header| header.saved_at)?;
    (last.root.parent().is_some() && last.root.is_dir()).then(|| LastFolder {
        path: last.root.to_string_lossy().into_owned(),
        at: epoch_millis(last.saved_at),
    })
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime};

    use midda_core::{Index, Progress, scan};

    use super::*;

    #[test]
    fn a_choice_is_kept_and_a_file_that_does_not_read_is_midda_as_it_comes() {
        let dir = tempfile::tempdir().expect("tempdir");
        let file = dir.path().join("data/window.json");
        assert_eq!(Settings::read(&file), Settings::default());
        let chosen = Settings { basis: SizeBasis::Logical };
        chosen.write(&file).expect("written");
        assert_eq!(Settings::read(&file), chosen);
        for text in ["{", "[]", "{\"basis\":\"weight\"}"] {
            std::fs::write(&file, text).expect("write");
            assert_eq!(Settings::read(&file), Settings::default(), "{text}");
        }
        // A choice of a newer version is not a reason to lose this one.
        std::fs::write(&file, "{\"basis\":\"logical\",\"later\":1}").expect("write");
        assert_eq!(Settings::read(&file), chosen);
    }

    #[test]
    fn the_folder_open_last_is_offered_while_it_is_there() {
        let dir = tempfile::tempdir().expect("tempdir");
        let indexes = dir.path().join("index");
        assert_eq!(last_folder(&indexes), None);
        let now = SystemTime::now();
        for (name, hours) in [("older", 5), ("newer", 2)] {
            let root = dir.path().join(name);
            std::fs::create_dir(&root).expect("create");
            let index = Index::new(scan(&root, &Progress::new()).expect("scan"), now);
            midda_core::fresh::store::save(&index, &indexes, now - Duration::from_secs(hours * 3600)).expect("saved");
        }
        std::fs::write(indexes.join("broken.midx"), "x").expect("write");
        let last = last_folder(&indexes).expect("one");
        assert!(last.path.ends_with("newer"), "{}", last.path);
        // The one open last is gone: the one before it was not open last.
        std::fs::remove_dir(dir.path().join("newer")).expect("remove");
        assert_eq!(last_folder(&indexes), None);
    }
}
