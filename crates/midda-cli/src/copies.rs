//! `midda copies`: the reader's files that hold the same bytes.
//!
//! What the window's Duplicates page finds, for a script or a person at a
//! terminal (ADR 0021). It looks and says; nothing is linked or deleted from
//! here. Linking asks which file of a set is kept, one set at a time, and
//! that is a question for a window.

use midda_core::duplicates::{self, Copies, Found, Hashes, Searching};
use midda_core::home::Home;
use midda_core::platform::{epoch_millis, real_path};
use midda_core::{RuleSet, Size, SizeBasis, Tree, consumers, words};
use serde::Serialize;

use crate::output::{Output, right};
use crate::{Copies as Asked, Done, interrupt, progress, scan};

/// How many sets are listed unless said.
const TOP: usize = 20;

/// What a search for copies found, as one document.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Answer {
    root: String,
    /// The shortest file looked at.
    smallest: u64,
    /// The sets, those whose linking gives most back first.
    sets: Vec<Set>,
    /// The sets past those listed.
    more: Option<More>,
    /// How many sets there are, and how many copies beside the files kept.
    count: u64,
    copies: u64,
    /// What the copies take, and what linking each to the file kept of its
    /// set would give back.
    holds: Size,
    frees: Size,
    /// Why the volume cannot give a file a second name, when it cannot: then
    /// nothing would come back by linking.
    refused: Option<String>,
    /// The files that could not be read, and are compared with nothing.
    unread: Vec<Unread>,
}

/// Files that hold the same bytes.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Set {
    /// The BLAKE3 hash of what they hold.
    digest: String,
    holds: Size,
    frees: Size,
    /// Every file, the one kept by default first.
    files: Vec<File>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct File {
    path: String,
    /// The one midda would keep: the rest are its copies.
    kept: bool,
    size: Size,
    modified: Option<i64>,
    /// How many names it has on the volume. A copy with more than one gives
    /// nothing back: its bytes stay under the others.
    names: u32,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct More {
    count: u64,
    frees: Size,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Unread {
    path: String,
    why: String,
}

/// Reads the folder asked about, then the files in it of one length, and says
/// which of them hold the same bytes.
pub fn run(asked: &Asked, home: Option<&Home>, output: &mut Output) -> Result<Done, String> {
    if asked.path.is_file() {
        return Err(format!(
            "{} is a file: copies are found by reading the files of a folder, and a picture of one holds none of them",
            asked.path.display()
        ));
    }
    let rules = scan::rules_of(home, output);
    let index = scan::read(&real_path(&asked.path), output)?;
    let found = search(index.tree(), &rules, output)?;
    let refused = duplicates::refused_on(index.tree().root_path());
    let answer = answer(index.tree(), found, refused, asked.top.unwrap_or(TOP));
    if asked.json {
        output.json(&answer);
    } else {
        tell(&answer, output);
    }
    Ok(Done::Whole)
}

fn search(tree: &Tree, rules: &RuleSet, output: &Output) -> Result<Found, String> {
    let sets = duplicates::candidates(tree, &consumers::classify(rules, tree, &rules.survey(tree)));
    let searching = Searching::new();
    interrupt::stops(&searching);
    let line = progress::Line::of(&searching, output.attended(), |searching| {
        format!(
            "Reading files of one length: {}, {} of {}",
            words::count(searching.files()),
            words::bytes(searching.bytes()),
            words::bytes(searching.of())
        )
    });
    let found = duplicates::find(sets, &mut Hashes::default(), &searching);
    drop(line);
    found.map_err(|error| error.to_string())
}

fn answer(tree: &Tree, found: Found, refused: Option<String>, top: usize) -> Answer {
    let listing = found.listing(SizeBasis::Allocated, refused.is_none(), top);
    Answer {
        root: tree.root_path().to_string_lossy().into_owned(),
        smallest: duplicates::SMALLEST,
        sets: listing.sets.iter().map(|&(copies, frees)| set(copies, frees)).collect(),
        more: (listing.more > 0).then_some(More {
            count: listing.more,
            frees: listing.more_frees,
        }),
        count: listing.count,
        copies: listing.copies,
        holds: listing.holds,
        frees: listing.frees,
        refused,
        unread: found
            .unread
            .iter()
            .map(|unread| Unread {
                path: unread.path.to_string_lossy().into_owned(),
                why: unread.why.clone(),
            })
            .collect(),
    }
}

fn set(copies: &Copies, frees: Size) -> Set {
    Set {
        digest: copies.key(),
        holds: copies.holds(),
        frees,
        files: copies
            .files
            .iter()
            .enumerate()
            .map(|(at, file)| File {
                path: file.path.to_string_lossy().into_owned(),
                kept: at == 0,
                size: file.size,
                modified: file.modified.and_then(epoch_millis),
                names: file.links,
            })
            .collect(),
    }
}

/// Prints `answer` for a person.
fn tell(answer: &Answer, output: &mut Output) {
    if answer.count == 0 {
        output.line(&format!(
            "No copies in {}: no two of your files of {} or more hold the same bytes. Windows' and programs' files are not looked at, nor what a rule finds whole.",
            answer.root,
            words::bytes(answer.smallest)
        ));
    }
    for set in &answer.sets {
        let size = if answer.refused.is_none() { set.frees } else { set.holds };
        for (at, file) in set.files.iter().enumerate() {
            let figure = if at == 0 { words::bytes(size.allocated) } else { String::new() };
            let copy = match (file.kept, file.names) {
                (true, _) => "",
                (false, 1) => "= ",
                (false, _) => "= (has other names, so linking it gives nothing back) ",
            };
            output.line(&format!("{}  {copy}{}", right(&figure, 8), file.path));
        }
    }
    if let Some(more) = &answer.more {
        output.line(&format!(
            "{}  in {} more {}",
            right(&words::bytes(more.frees.allocated), 8),
            words::count(more.count),
            sets(more.count)
        ));
    }
    if answer.count > 0 {
        output.line("");
        output.line(&sum(answer));
    }
    if let Some(first) = answer.unread.first() {
        output.line("");
        output.line(&format!(
            "{} could not be read, and {} compared with nothing. The first: {}: {}",
            words::count(answer.unread.len() as u64),
            if answer.unread.len() == 1 { "is" } else { "are" },
            first.path,
            first.why
        ));
    }
}

/// What there is in all, and what can be done about it.
fn sum(answer: &Answer) -> String {
    let there = format!(
        "{} {} in {} {}",
        words::count(answer.copies),
        if answer.copies == 1 { "copy" } else { "copies" },
        words::count(answer.count),
        sets(answer.count)
    );
    answer.refused.as_ref().map_or_else(
        || {
            format!(
                "{there}: linking them gives back {}. Nothing is linked from here - midda's window does it, under Duplicates, and asks which file is kept.",
                words::bytes(answer.frees.allocated)
            )
        },
        |why| {
            format!(
                "{there} take {}, and cannot be linked: {why}. midda does not delete copies; which of them you do not need is yours to say.",
                words::bytes(answer.holds.allocated)
            )
        },
    )
}

const fn sets(count: u64) -> &'static str {
    if count == 1 { "set" } else { "sets" }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::*;
    use crate::output::tests::printed;

    const LENGTH: usize = 2 << 20;

    fn write(path: &Path, byte: u8, length: usize) {
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("create");
        std::fs::write(path, vec![byte; length]).expect("write");
    }

    fn of(path: PathBuf) -> Asked {
        Asked { path, json: false, top: None }
    }

    /// Two sets of copies, a file of one length with other bytes, and a home
    /// nobody else has.
    fn fixture() -> (tempfile::TempDir, PathBuf, Home) {
        // Not in the system's temporary folder: what is in it is Windows',
        // and only the reader's own files are searched for copies.
        let target = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target");
        std::fs::create_dir_all(target).expect("the build's folder");
        let dir = tempfile::tempdir_in(target).expect("tempdir");
        let root = dir.path().join("disk");
        for name in ["photos/one.jpg", "backup/one.jpg", "backup/one (1).jpg"] {
            write(&root.join(name), b'a', LENGTH);
        }
        for name in ["film.mkv", "backup/film.mkv"] {
            write(&root.join(name), b'b', LENGTH + 4096);
        }
        write(&root.join("other.jpg"), b'c', LENGTH);
        write(&root.join("small.jpg"), b'a', 100);
        write(&root.join("small (1).jpg"), b'a', 100);
        let home = Home::at(dir.path().join("data"), dir.path().join("config"));
        (dir, root, home)
    }

    #[test]
    fn copies_are_told_to_a_program() {
        let (_dir, root, home) = fixture();
        let (mut output, out, _) = printed();
        assert_eq!(
            run(
                &Asked {
                    json: true,
                    ..of(root.clone())
                },
                Some(&home),
                &mut output
            ),
            Ok(Done::Whole)
        );
        let answer: serde_json::Value = serde_json::from_str(&out.text()).expect("one JSON document");
        let keys = |value: &serde_json::Value| value.as_object().expect("an object").keys().cloned().collect::<Vec<_>>().join(" ");
        assert_eq!(keys(&answer), "copies count frees holds more refused root sets smallest unread");
        assert_eq!(keys(&answer["sets"][0]), "digest files frees holds");
        assert_eq!(keys(&answer["sets"][0]["files"][0]), "kept modified names path size");
        assert_eq!((answer["count"].as_u64(), answer["copies"].as_u64()), (Some(2), Some(3)));
        let photos = &answer["sets"][0]["files"];
        assert_eq!(photos.as_array().map(Vec::len), Some(3), "the set that gives most back is first");
        let kept: Vec<bool> = photos.as_array().expect("files").iter().filter_map(|file| file["kept"].as_bool()).collect();
        assert_eq!(kept, [true, false, false]);
        assert!(!home.data().exists(), "nothing is kept");
        assert!(root.join("backup/one.jpg").exists(), "and nothing is touched");
    }

    #[test]
    fn copies_are_told_to_a_person() {
        let (_dir, root, home) = fixture();
        let (mut output, out, _) = printed();
        run(
            &Asked {
                top: Some(1),
                ..of(root.clone())
            },
            Some(&home),
            &mut output,
        )
        .expect("searched");
        let text = out.text();
        assert!(text.contains("one (1).jpg") && !text.contains("film.mkv"), "one set listed: {text}");
        assert!(text.contains("in 1 more set\n") && text.contains("3 copies in 2 sets"), "{text}");

        std::fs::remove_dir_all(root.join("backup")).expect("remove");
        let (mut output, out, _) = printed();
        run(&of(root), Some(&home), &mut output).expect("searched");
        assert!(out.text().starts_with("No copies in "), "{}", out.text());
    }

    #[test]
    fn a_picture_has_no_files_to_read() {
        let (dir, _, home) = fixture();
        let file = dir.path().join("disk.midx");
        write(&file, b'x', 10);
        let (mut output, _, _) = printed();
        let why = run(&of(file), Some(&home), &mut output).expect_err("refused");
        assert!(why.contains("picture"), "{why}");
    }
}
