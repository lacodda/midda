//! A picture of a folder written to a file, in the form its name asks for.
//!
//! Four forms, told apart by the file's extension, so that no door has a
//! second way of saying which one is meant:
//!
//! - **`.midx`**, the whole picture: every entry, in the format an index is
//!   saved in ([`crate::fresh::store`]). The one form midda opens again.
//! - **`.json`**, what [`Report`] says, for a program.
//! - **`.csv`**, the entries of that report as a table, for a spreadsheet.
//! - **`.md`**, the same as text for a person or an assistant: why it is full,
//!   who holds what, and the largest entries.
//!
//! The last three are of a report, cut to the entries it lists; what was cut
//! is a line of its own in each, so none of them passes for the whole.
//!
//! See `docs/adr/0023-a-picture-in-four-files.md`.

use std::fmt::Write as _;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::Serialize;

use crate::fresh::{Index, store};
use crate::report::{Entry, Report};
use crate::tree::Kind;
use crate::words;

/// How much of a folder is listed: how many entries of each, the largest
/// first, and how many levels down.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Listed {
    pub top: usize,
    pub depth: usize,
}

/// What is listed for somebody to read, when they do not say: a screenful.
pub const READ: Listed = Listed { top: 20, depth: 1 };

/// What is listed to look for something in.
pub const SEARCHED: Listed = Listed { top: 100, depth: 3 };

/// What a picture is written as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// The whole picture, which midda opens again.
    Index,
    Json,
    Csv,
    Markdown,
}

impl Format {
    pub const ALL: [Self; 4] = [Self::Index, Self::Json, Self::Csv, Self::Markdown];

    /// What the name of such a file ends in.
    #[must_use]
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Index => store::EXTENSION,
            Self::Json => "json",
            Self::Csv => "csv",
            Self::Markdown => "md",
        }
    }

    /// The form the name of `file` asks for, when it asks for one of them.
    #[must_use]
    pub fn of(file: &Path) -> Option<Self> {
        let extension = file.extension()?;
        Self::ALL.into_iter().find(|format| extension.eq_ignore_ascii_case(format.extension()))
    }
}

/// `index` in `format`, ready to be put in a file: as of `at`, the moment it
/// is a picture of. `report` is asked for only by the forms that are of one,
/// with what such a file lists unless the reader said: a text is read, and a
/// table and JSON are searched.
///
/// Apart from [`put`] for the reason an index is written in two halves
/// ([`store::Encoded`]): this half needs the tree, and the other needs only
/// the bytes and can take seconds.
#[must_use]
pub fn written(format: Format, index: &Index, at: SystemTime, report: impl FnOnce(Listed) -> Report) -> Vec<u8> {
    match format {
        Format::Index => store::encode(index, at).into_bytes(),
        Format::Json => json(&report(SEARCHED)).into_bytes(),
        Format::Csv => csv(&report(SEARCHED)).into_bytes(),
        Format::Markdown => markdown(&report(READ)).into_bytes(),
    }
}

/// Puts `bytes` in `file`, replacing what was there only once the new file is
/// whole. The folder it goes in has to exist.
///
/// # Errors
///
/// When the file cannot be written, or the one there cannot be replaced: a
/// spreadsheet holds the table it has open. Nothing is left beside it then.
pub fn put(bytes: &[u8], file: &Path) -> std::io::Result<()> {
    let mut partial = file.as_os_str().to_owned();
    partial.push(".partial");
    let partial = PathBuf::from(partial);
    let done = whole(bytes, &partial).and_then(|()| std::fs::rename(&partial, file));
    if done.is_err() {
        let _ = std::fs::remove_file(&partial);
    }
    done
}

fn whole(bytes: &[u8], file: &Path) -> std::io::Result<()> {
    let mut out = std::fs::File::create(file)?;
    out.write_all(bytes)?;
    out.sync_all()
}

/// `answer` as JSON, with every character past ASCII written as `\uXXXX`.
///
/// The same document to any reader of JSON, and the only one that survives
/// every way there: Windows PowerShell and `cmd` read a program's output in
/// the console's code page, and Windows PowerShell reads a file with no mark
/// in the account's, where the UTF-8 of `Документы` arrives as something else
/// and a script that then opens the path finds nothing.
///
/// # Panics
///
/// If `answer` cannot be JSON - a map keyed by something other than text -
/// which no document of midda's is.
#[must_use]
pub fn json(answer: &impl Serialize) -> String {
    let mut text = ascii(&serde_json::to_string_pretty(answer).expect("midda's documents are JSON"));
    text.push('\n');
    text
}

/// `json` with every character past ASCII written as an escape. Outside its
/// strings JSON is ASCII already, so every character met is in one.
fn ascii(json: &str) -> String {
    let mut out = String::with_capacity(json.len());
    for character in json.chars() {
        if character.is_ascii() {
            out.push(character);
        } else {
            for unit in character.encode_utf16(&mut [0_u16; 2]) {
                let _ = write!(out, "\\u{unit:04x}");
            }
        }
    }
    out
}

/// The first line of a table.
const COLUMNS: &str = "depth,path,kind,allocated,logical,entries,modified_utc,accessed_utc";

/// The entries of `report` as a table, the folder itself first: RFC 4180,
/// with the mark a spreadsheet needs to read it as UTF-8.
///
/// An entry's own figures are what it holds, folders included, so a sum down
/// the column counts a folder and what is in it: `depth` is there to pick one
/// level by. A `rest` line is what a folder has past the entries listed, and
/// makes each level add up to the entry above it.
#[must_use]
pub fn csv(report: &Report) -> String {
    let mut out = format!("\u{feff}{COLUMNS}\r\n");
    rows(&report.root, 0, &mut out);
    out
}

fn rows(entry: &Entry, depth: usize, out: &mut String) {
    let kind = match entry.kind {
        Kind::Directory => "directory",
        Kind::File => "file",
    };
    let _ = write!(
        out,
        "{depth},{},{kind},{},{},{},{},{}\r\n",
        field(&entry.path),
        entry.size.allocated,
        entry.size.logical,
        entry.entries,
        entry.modified.map(moment).unwrap_or_default(),
        entry.accessed.map(moment).unwrap_or_default(),
    );
    for child in entry.children.iter().flatten() {
        rows(child, depth + 1, out);
    }
    if let Some(more) = entry.more {
        let _ = write!(
            out,
            "{},{},rest,{},{},{},,\r\n",
            depth + 1,
            field(&entry.path),
            more.size.allocated,
            more.size.logical,
            more.count
        );
    }
}

/// One value of a table, quoted when it has to be.
///
/// No value here can be read as a formula by a spreadsheet: a path starts
/// with a drive, a share or a slash, and everything else is a number or a
/// word of midda's. A column of bare names would not be so safe - a file may
/// be called `=cmd|...` - and is not there for that reason.
fn field(text: &str) -> String {
    if text.contains([',', '"', '\r', '\n']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.to_owned()
    }
}

/// Milliseconds since the Unix epoch as a spreadsheet reads a time, in UTC:
/// `2026-12-30 13:47:10`.
fn moment(millis: i64) -> String {
    let seconds = millis.div_euclid(1000);
    let (days, second) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));
    let (year, month, day) = date(days);
    format!("{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02}", second / 3600, second / 60 % 60, second % 60)
}

/// The date `days` after 1970-01-01, in the calendar's own cycle of 400 years.
const fn date(days: i64) -> (i64, i64, i64) {
    // Counted from 1 March of the year 0, so that a leap day is the last day
    // of its year and every month before it has a fixed place.
    let days = days + 719_468;
    let cycle = days.div_euclid(146_097);
    let day_of_cycle = days.rem_euclid(146_097);
    let year_of_cycle = (day_of_cycle - day_of_cycle / 1460 + day_of_cycle / 36_524 - day_of_cycle / 146_096) / 365;
    let day_of_year = day_of_cycle - (365 * year_of_cycle + year_of_cycle / 4 - year_of_cycle / 100);
    let month_from_march = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_from_march + 2) / 5 + 1;
    let month = if month_from_march < 10 { month_from_march + 3 } else { month_from_march - 9 };
    let year = year_of_cycle + cycle * 400 + if month <= 2 { 1 } else { 0 };
    (year, month, day)
}

/// `report` as Markdown: the paragraph and who holds what, as the window
/// copies them, and the largest entries under it.
#[must_use]
pub fn markdown(report: &Report) -> String {
    let mut out = report.brief.clone();
    if report.root.children.as_ref().is_some_and(|children| !children.is_empty()) {
        out.push_str("\n**The largest in it**\n\n");
        out.push_str(&entries(&report.root));
    }
    out
}

/// The entries listed in `entry` as a list in Markdown, each with its size
/// and what share of `entry` that is. Empty for a file.
#[must_use]
pub fn entries(entry: &Entry) -> String {
    let mut out = String::new();
    largest(entry, entry.size.allocated, 0, &mut out);
    out
}

fn largest(entry: &Entry, whole: u64, depth: usize, out: &mut String) {
    let set_in = "  ".repeat(depth);
    let figures = |size: u64| format!("{} ({})", words::bytes(size), words::share(size, whole));
    for child in entry.children.iter().flatten() {
        let name = if child.kind == Kind::Directory {
            format!("{}{}", child.name, std::path::MAIN_SEPARATOR)
        } else {
            child.name.clone()
        };
        let _ = writeln!(out, "{set_in}- {} {}", words::code(&name), figures(child.size.allocated));
        largest(child, whole, depth + 1, out);
    }
    if let Some(more) = entry.more {
        let _ = writeln!(out, "{set_in}- {} more {}", words::count(more.count), figures(more.size.allocated));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::report::Asked;
    use crate::rules::RuleSet;
    use crate::scanner::{Progress, Scanner as _};
    use crate::walk::WalkScanner;

    fn write(path: &Path, bytes: usize) {
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("create");
        std::fs::write(path, vec![b'x'; bytes]).expect("write");
    }

    /// A folder with a name in it that a table and a text both have to mind.
    fn fixture() -> (tempfile::TempDir, Index) {
        let dir = tempfile::tempdir().expect("tempdir");
        write(&dir.path().join("Отпуск, 2026/one.bin"), 90_000);
        write(&dir.path().join("Отпуск, 2026/two.bin"), 30_000);
        write(&dir.path().join("a `quoted` name/one.bin"), 20_000);
        write(&dir.path().join("notes.txt"), 9_000);
        write(&dir.path().join("small.txt"), 10);
        let tree = WalkScanner::new().scan(dir.path(), &Progress::new()).expect("scan");
        (dir, Index::new(tree, SystemTime::now()))
    }

    fn report(index: &Index, top: usize, depth: usize) -> Report {
        Report::of(
            index,
            RuleSet::shipped(),
            Asked {
                top,
                depth,
                at: SystemTime::now(),
                took: None,
                space: None,
            },
        )
    }

    /// The lines of a table as its reader has them: quotes undone.
    fn read(csv: &str) -> Vec<Vec<String>> {
        let text = csv.strip_prefix('\u{feff}').expect("the mark a spreadsheet reads UTF-8 by");
        let mut lines = vec![vec![String::new()]];
        let mut quoted = false;
        let mut characters = text.chars().peekable();
        while let Some(character) = characters.next() {
            let line = lines.last_mut().expect("a line");
            match character {
                '"' if quoted && characters.peek() == Some(&'"') => {
                    characters.next();
                    line.last_mut().expect("a value").push('"');
                }
                '"' => quoted = !quoted,
                ',' if !quoted => line.push(String::new()),
                '\r' if !quoted => {}
                '\n' if !quoted => lines.push(vec![String::new()]),
                character => line.last_mut().expect("a value").push(character),
            }
        }
        assert_eq!(lines.pop(), Some(vec![String::new()]), "the last line is ended");
        lines
    }

    #[test]
    fn a_file_is_what_its_name_says() {
        for (name, format) in [
            ("disk.midx", Some(Format::Index)),
            ("disk.JSON", Some(Format::Json)),
            ("a.b.csv", Some(Format::Csv)),
            ("disk.md", Some(Format::Markdown)),
            ("disk.txt", None),
            ("disk", None),
            (".csv", None),
        ] {
            assert_eq!(Format::of(Path::new(name)), format, "{name}");
        }
    }

    #[test]
    fn each_level_of_a_table_adds_up_to_the_line_above() {
        let (_dir, index) = fixture();
        let report = report(&index, 2, 2);
        let lines = read(&csv(&report));
        assert_eq!(lines[0].join(","), COLUMNS);
        assert!(lines.iter().all(|line| line.len() == lines[0].len()), "{lines:?}");

        let level = |depth: &'static str| lines[1..].iter().filter(move |line| line[0] == depth);
        let sum = |depth, column: usize| level(depth).map(|line| line[column].parse::<u64>().expect("a number")).sum::<u64>();
        for column in [3, 4] {
            assert_eq!(sum("0", column), sum("1", column), "column {column}");
        }
        let rest = level("1").find(|line| line[2] == "rest").expect("what was cut");
        assert_eq!((rest[1].as_str(), rest[5].as_str()), (report.root.path.as_str(), "2"));

        let folder = level("1").next().expect("the largest");
        assert!(folder[1].ends_with("Отпуск, 2026"), "{}", folder[1]);
        assert_eq!((folder[2].as_str(), folder[4].as_str()), ("directory", "120000"));
        assert_eq!(folder[6].len(), "2026-12-30 13:47:10".len(), "{}", folder[6]);
    }

    #[test]
    fn a_moment_is_written_as_the_calendar_has_it() {
        for (seconds, said) in [
            (0, "1970-01-01 00:00:00"),
            (-1, "1969-12-31 23:59:59"),
            (951_782_400, "2000-02-29 00:00:00"),
            (1_709_251_199, "2024-02-29 23:59:59"),
            (1_709_251_200, "2024-03-01 00:00:00"),
            (1_798_649_230, "2026-12-30 16:47:10"),
            (4_107_542_400, "2100-03-01 00:00:00"),
            (-11_644_473_600, "1601-01-01 00:00:00"),
        ] {
            assert_eq!(moment(seconds * 1000), said);
        }
        assert_eq!(moment(-1), "1969-12-31 23:59:59", "a part of a second is of the second it is in");
    }

    #[test]
    fn the_text_lists_what_the_report_does() {
        let (_dir, index) = fixture();
        let text = markdown(&report(&index, 3, 2));
        assert!(text.starts_with("**What fills "), "{text}");
        let list = text.split_once("**The largest in it**\n\n").expect("the list").1;
        let lines: Vec<&str> = list.lines().collect();
        assert!(lines[0].starts_with(&format!("- `Отпуск, 2026{}` ", std::path::MAIN_SEPARATOR)), "{list}");
        assert!(lines[1].starts_with("  - `one.bin` "), "{list}");
        assert!(list.contains(&format!("- ``a `quoted` name{}`` ", std::path::MAIN_SEPARATOR)), "{list}");
        assert!(lines.last().is_some_and(|line| line.starts_with("- 1 more ")), "{list}");
    }

    #[test]
    fn json_is_ascii_and_reads_back_as_it_was() {
        let name = "Документы \u{1f4c1} \"x\\y\"";
        let text = json(&serde_json::json!({ "name": name }));
        assert!(text.is_ascii() && text.ends_with("}\n"), "{text}");
        let read: serde_json::Value = serde_json::from_str(&text).expect("JSON");
        assert_eq!(read["name"], name);
    }

    #[test]
    fn a_file_that_cannot_be_replaced_leaves_nothing_beside_it() {
        let dir = tempfile::tempdir().expect("tempdir");
        let file = dir.path().join("disk.csv");
        put(b"one", &file).expect("written");
        put(b"two", &file).expect("replaced");
        assert_eq!(std::fs::read(&file).expect("read"), b"two");

        // A folder under the file's name: no rename replaces it.
        let taken = dir.path().join("taken.csv");
        std::fs::create_dir(&taken).expect("create");
        write(&taken.join("x"), 1);
        assert!(put(b"three", &taken).is_err());
        let names: Vec<_> = std::fs::read_dir(dir.path())
            .expect("list")
            .map(|entry| entry.expect("entry").file_name())
            .collect();
        assert_eq!(names.len(), 2, "{names:?}");
    }
}
