//! "Analyze in midda" on the menu Explorer opens over a folder and a drive.
//!
//! Off until the reader turns it on, from the first screen, and gone when they
//! turn it off. Written under this account's own `Software\Classes`, so it
//! takes no administrator and changes nothing for anybody else.
//!
//! Verbs in the registry rather than an extension in a DLL: nothing of midda's
//! is loaded into Explorer, and on Windows 11 the short menu takes entries
//! only from a signed package - without one an extension lands under "Show
//! more options", which is where these are.
//!
//! midda is a program in a folder the reader unpacked, not yet one an
//! installer keeps in its place. Moved or replaced by a newer version beside
//! it, the entry would start nothing, so a window that opens and finds it
//! pointing at a file that is gone points it at itself ([`mend`]).

use std::path::{Path, PathBuf};

/// Whether the entry is on the menu.
///
/// Off the window's thread, as everything that asks the system is.
#[tauri::command(async)]
pub fn folder_menu() -> bool {
    imp::is_on(imp::CLASSES)
}

/// Puts the entry on the menu, or takes it off. Whether it is on now.
///
/// # Errors
///
/// When the registry would not be written: a policy can forbid it.
#[tauri::command(async)]
pub fn set_folder_menu(on: bool) -> Result<bool, String> {
    if on {
        let program = std::env::current_exe().map_err(|error| format!("cannot find this program: {error}"))?;
        imp::put(imp::CLASSES, &program)?;
    } else {
        imp::take_off(imp::CLASSES)?;
    }
    Ok(imp::is_on(imp::CLASSES))
}

/// Points the entry at this program when the one it names is gone. Nothing
/// when the reader has no entry, or it starts a midda that is there.
pub fn mend() {
    if let Ok(program) = std::env::current_exe() {
        mend_in(imp::CLASSES, &program);
    }
}

fn mend_in(classes: &str, program: &Path) {
    let gone = imp::command(classes)
        .and_then(|command| program_of(&command))
        .is_some_and(|there| !there.is_file());
    if gone {
        // Nobody to tell: the entry was dead before this and still is.
        let _ = imp::put(classes, program);
    }
}

/// The program a command line starts: what is in its first quotes.
fn program_of(command: &str) -> Option<PathBuf> {
    command.strip_prefix('"')?.split_once('"').map(|(program, _)| PathBuf::from(program))
}

#[cfg(windows)]
mod imp {
    use std::path::Path;

    use windows_registry::{CURRENT_USER, Key};

    /// Where this account's own entries are.
    pub(super) const CLASSES: &str = r"Software\Classes";

    /// What each entry is on, and how Explorer says the folder there: the one
    /// clicked, or the one whose empty space was. The first of them is the
    /// one asked whether the entry is on.
    const PLACES: [(&str, &str); 3] = [("Directory", "%1"), ("Drive", "%1"), (r"Directory\Background", "%V")];

    const NAME: &str = "Analyze in midda";

    fn verb(classes: &str, place: &str) -> String {
        format!(r"{classes}\{place}\shell\midda")
    }

    /// What the entry runs, when there is one.
    pub(super) fn command(classes: &str) -> Option<String> {
        CURRENT_USER
            .open(format!(r"{}\command", verb(classes, PLACES[0].0)))
            .and_then(|key| key.get_string(""))
            .ok()
    }

    pub(super) fn is_on(classes: &str) -> bool {
        command(classes).is_some()
    }

    pub(super) fn put(classes: &str, program: &Path) -> Result<(), String> {
        let program = program.to_string_lossy();
        for (place, folder) in PLACES {
            let write = || -> windows_registry::Result<()> {
                let key = CURRENT_USER.create(verb(classes, place))?;
                key.set_string("", NAME)?;
                key.set_string("Icon", format!("\"{program}\",0"))?;
                // Of five folders selected Explorer would start five windows.
                key.set_string("MultiSelectModel", "Single")?;
                key.create("command")?.set_string("", format!("\"{program}\" --scan \"{folder}\""))
            };
            if let Err(error) = write() {
                // All of it or none: an entry on folders and not on drives
                // would be taken for how it is meant to be.
                let _ = take_off(classes);
                return Err(format!("the menu could not be changed: {error}"));
            }
        }
        Ok(())
    }

    pub(super) fn take_off(classes: &str) -> Result<(), String> {
        let mut failed = None;
        for (place, _) in PLACES {
            let shell = format!(r"{classes}\{place}\shell");
            let Ok(key) = CURRENT_USER.options().read().write().open(&shell) else {
                continue;
            };
            if key.open("midda").is_ok()
                && let Err(error) = remove(&key)
            {
                failed = Some(error);
            }
        }
        failed.map_or(Ok(()), |error| Err(format!("the menu could not be changed: {error}")))
    }

    fn remove(shell: &Key) -> windows_registry::Result<()> {
        shell.remove_tree("midda")
    }
}

#[cfg(not(windows))]
mod imp {
    use std::path::Path;

    pub(super) const CLASSES: &str = "";

    pub(super) const fn command(_classes: &str) -> Option<String> {
        None
    }

    pub(super) const fn is_on(_classes: &str) -> bool {
        false
    }

    pub(super) fn put(_classes: &str, _program: &Path) -> Result<(), String> {
        Err("Explorer is Windows'".to_owned())
    }

    pub(super) const fn take_off(_classes: &str) -> Result<(), String> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_says_which_program_it_starts() {
        assert_eq!(
            program_of(r#""C:\My tools\midda-desktop.exe" --scan "%1""#),
            Some(PathBuf::from(r"C:\My tools\midda-desktop.exe"))
        );
        assert_eq!(program_of("midda-desktop.exe --scan %1"), None, "not one midda wrote");
    }

    /// A corner of the registry of the test's own, gone when it is done:
    /// nothing here reaches the menus of whoever runs it.
    #[cfg(windows)]
    struct Corner(String);

    #[cfg(windows)]
    impl Corner {
        fn new(name: &str) -> Self {
            Self(format!(r"Software\lacodda-midda-test-{}-{name}", std::process::id()))
        }
    }

    #[cfg(windows)]
    impl Drop for Corner {
        fn drop(&mut self) {
            let _ = windows_registry::CURRENT_USER.remove_tree(&self.0);
        }
    }

    #[cfg(windows)]
    #[test]
    fn the_entry_is_on_folders_and_drives_and_leaves_nothing_behind() {
        let corner = Corner::new("on");
        let classes = corner.0.as_str();
        // Somebody else's entry in the same place, which stays.
        let shell = format!(r"{classes}\Directory\shell");
        windows_registry::CURRENT_USER.create(format!(r"{shell}\other")).expect("a neighbour");

        assert!(!imp::is_on(classes));
        imp::put(classes, Path::new(r"C:\My tools\midda-desktop.exe")).expect("put");
        assert!(imp::is_on(classes));
        for (place, folder) in [("Directory", "%1"), ("Drive", "%1"), (r"Directory\Background", "%V")] {
            let key = windows_registry::CURRENT_USER.open(format!(r"{classes}\{place}\shell\midda")).expect(place);
            assert_eq!(key.get_string("").as_deref(), Ok("Analyze in midda"));
            assert_eq!(
                key.open("command").and_then(|command| command.get_string("")),
                Ok(format!(r#""C:\My tools\midda-desktop.exe" --scan "{folder}""#))
            );
        }

        imp::take_off(classes).expect("taken off");
        assert!(!imp::is_on(classes));
        let left: Vec<String> = windows_registry::CURRENT_USER
            .open(&shell)
            .and_then(|key| Ok(key.keys()?.collect()))
            .expect("the place");
        assert_eq!(left, ["other"]);
        imp::take_off(classes).expect("nothing to take off is done");
    }

    #[cfg(windows)]
    #[test]
    fn an_entry_whose_program_is_gone_is_pointed_at_this_one() {
        let corner = Corner::new("mend");
        let classes = corner.0.as_str();
        let dir = tempfile::tempdir().expect("tempdir");
        let (old, new) = (dir.path().join("old.exe"), dir.path().join("new.exe"));
        std::fs::write(&old, "").expect("write");
        std::fs::write(&new, "").expect("write");

        mend_in(classes, &new);
        assert!(!imp::is_on(classes), "nobody asked for an entry");
        imp::put(classes, &old).expect("put");
        mend_in(classes, &new);
        assert_eq!(
            imp::command(classes).as_deref().and_then(program_of),
            Some(old.clone()),
            "one that works is left"
        );
        std::fs::remove_file(&old).expect("remove");
        mend_in(classes, &new);
        assert_eq!(imp::command(classes).as_deref().and_then(program_of), Some(new));
    }
}
