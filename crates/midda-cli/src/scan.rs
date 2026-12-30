//! `midda scan`: what occupies a folder, here or in a picture of one.

use std::path::Path;
use std::time::{Instant, SystemTime};

use midda_core::consumers::story;
use midda_core::export::{self, Format, Listed, READ};
use midda_core::fresh::store;
use midda_core::home::Home;
use midda_core::platform::{real_path, space_of};
use midda_core::recycled::ago;
use midda_core::report::{Asked, Entry, Report};
use midda_core::rules::own;
use midda_core::{Index, Progress, RuleSet, scan, words};

use crate::output::{Output, right};
use crate::{Done, Scan, interrupt, progress};

/// How wide a size is set, and a share: `1023 GB`, `<0.1%`.
const SIZE: usize = 8;
const SHARE: usize = 6;

/// Reads the folder or the picture asked about, writes it to a file when
/// asked, and prints what it says.
pub fn run(asked: &Scan, home: Option<&Home>, output: &mut Output) -> Result<Done, String> {
    let files = asked
        .out
        .iter()
        .map(|file| Ok((file.as_path(), format_of(file)?)))
        .collect::<Result<Vec<(&Path, Format)>, String>>()?;
    let rules = rules_of(home, output);
    let picture = asked.path.is_file();
    let (index, at, took, space) = if picture {
        let saved = store::load_file(&asked.path).map_err(|why| format!("{}: {}", asked.path.display(), why.of_a_file()))?;
        (saved.index, saved.saved_at, None, None)
    } else {
        let root = real_path(&asked.path);
        let started = Instant::now();
        let index = read(&root, output)?;
        let took = started.elapsed();
        (index, SystemTime::now(), Some(took), space_of(&root))
    };

    let report = |unless_said: Listed| {
        let asked = Asked {
            top: asked.top.unwrap_or(unless_said.top),
            depth: asked.depth.map_or(unless_said.depth, usize::from),
            at,
            took,
            space,
        };
        Report::of(&index, &rules, asked)
    };
    for &(file, format) in &files {
        // Written as of the moment it is a picture of: a copy of a picture is
        // not a newer one.
        let bytes = export::written(format, &index, at, report);
        export::put(&bytes, file).map_err(|error| format!("{} could not be written: {error}", file.display()))?;
    }

    let report = report(READ);
    if asked.json {
        output.json(&report);
    } else if asked.markdown {
        output.text(&export::markdown(&report));
    } else {
        tell(
            &report,
            picture.then_some((asked.path.as_path(), at)),
            story::is_volume(index.tree().root_path()),
            output,
        );
    }
    for (file, format) in files {
        let bytes = words::bytes(std::fs::metadata(file).map_or(0, |metadata| metadata.len()));
        let file = file.display();
        output.aside(&match format {
            Format::Index => {
                format!("The picture is in {file} ({bytes}): open it in midda's window, on any computer. It holds the names of everything under the folder.")
            }
            Format::Json | Format::Csv | Format::Markdown => {
                format!("Written to {file} ({bytes}): the largest entries, and the rest of each folder as one line.")
            }
        });
    }
    Ok(Done::Whole)
}

/// Reads `root` in full, counting as it goes.
pub fn read(root: &Path, output: &Output) -> Result<Index, String> {
    let progress = Progress::new();
    interrupt::stops(&progress);
    let line = progress::Line::of(&progress, output.attended(), |progress| progress::said(progress, "Reading"));
    let tree = scan(root, &progress);
    drop(line);
    Ok(Index::new(tree.map_err(|error| error.to_string())?, SystemTime::now()))
}

/// The reader's own rules with midda's, as the window has them. A file of
/// theirs that does not read is said, and costs only itself: here it names
/// what things are, and nothing is deleted by it.
pub fn rules_of(home: Option<&Home>, output: &mut Output) -> RuleSet {
    let Some(home) = home else {
        return RuleSet::shipped().clone();
    };
    let (rules, files) = own::load(&home.rules());
    for file in files {
        if let Some(why) = file.refused {
            output.aside(&format!("midda: {} in {} is not used: {why}", file.name, home.rules().display()));
        }
    }
    rules
}

/// What `file` is to hold, by its name. One that says nothing midda writes is
/// refused before anything is read: minutes later is a poor time to learn it.
fn format_of(file: &Path) -> Result<Format, String> {
    Format::of(file).ok_or_else(|| {
        format!(
            "--out writes what the name of the file says, and {} says nothing midda writes. There are .midx, the whole picture, which midda opens again; .csv, a table; .json; and .md, a text.",
            file.display()
        )
    })
}

/// Prints `report` for a person. `picture` is the file it was read from and
/// the moment it is of, when it was.
fn tell(report: &Report, picture: Option<(&Path, SystemTime)>, volume: bool, output: &mut Output) {
    let root = &report.root;
    output.line(&format!(
        "{}  {} on disk, {} {}",
        root.path,
        words::bytes(root.size.allocated),
        words::count(root.entries),
        if root.entries == 1 { "entry" } else { "entries" }
    ));
    match picture {
        Some((file, at)) => output.line(&format!("A picture from {}, taken {}.", file.display(), ago(SystemTime::now(), at))),
        None => output.line(&format!("{}.", how(report))),
    }
    if let Some(reason) = &report.fallback {
        output.line(&format!("{}.", capitalised(reason)));
    }
    output.line("");
    output.line(&report.story);
    output.line("");
    listed(root, root.size.allocated, 0, output);

    if report.consumers.len() > 1 {
        output.line("");
        output.line(if volume { "What the drive is for" } else { "What it is for" });
        for share in &report.consumers {
            let can_go = if share.frees.allocated > 0 {
                format!(", {} of it can go", words::bytes(share.frees.allocated))
            } else {
                String::new()
            };
            output.line(&format!(
                "{} {}  {}{can_go}",
                right(&words::bytes(share.size.allocated), SIZE),
                right(&words::share(share.size.allocated, root.size.allocated), SHARE),
                share.label
            ));
        }
    }
    if !report.skipped.is_empty() {
        output.line("");
        output.line(&format!(
            "{} could not be read, and {} in no figure above. The first: {}: {}",
            words::count(report.skipped.len() as u64),
            if report.skipped.len() == 1 { "is" } else { "are" },
            report.skipped[0].path.display(),
            report.skipped[0].reason
        ));
    }
}

/// How the folder was read, and how long it took.
fn how(report: &Report) -> String {
    let way = if report.scanned_by == "mft" {
        "Read from the MFT"
    } else {
        "Walked folder by folder"
    };
    report
        .took_ms
        .map_or_else(|| way.to_owned(), |took| format!("{way} in {}", words::duration(took)))
}

/// The entries listed in `entry`, each with what it takes and what share of
/// `whole` that is, and the rest as one line.
fn listed(entry: &Entry, whole: u64, depth: usize, output: &mut Output) {
    let Some(children) = &entry.children else {
        return;
    };
    for child in children {
        let name = if child.kind == midda_core::Kind::Directory {
            format!("{}{}", child.name, std::path::MAIN_SEPARATOR)
        } else {
            child.name.clone()
        };
        output.line(&line(child.size.allocated, whole, depth, &name));
        listed(child, whole, depth + 1, output);
    }
    if let Some(more) = entry.more {
        let name = format!("{} more", words::count(more.count));
        output.line(&line(more.size.allocated, whole, depth, &name));
    }
}

/// One line of the list: how much, what share, and what, set in by its depth.
fn line(size: u64, whole: u64, depth: usize, name: &str) -> String {
    format!(
        "{} {}  {}{name}",
        right(&words::bytes(size), SIZE),
        right(&words::share(size, whole), SHARE),
        "  ".repeat(depth)
    )
}

fn capitalised(text: &str) -> String {
    let mut characters = text.chars();
    characters
        .next()
        .map_or_else(String::new, |first| first.to_uppercase().chain(characters).collect())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::output::tests::printed;

    fn write(path: &Path, bytes: usize) {
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("create");
        std::fs::write(path, vec![b'x'; bytes]).expect("write");
    }

    fn of(path: PathBuf) -> Scan {
        Scan {
            path,
            json: false,
            markdown: false,
            out: Vec::new(),
            top: None,
            depth: None,
        }
    }

    /// A folder to read and a home nobody else has.
    fn fixture() -> (tempfile::TempDir, PathBuf, Home) {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path().join("disk");
        write(&root.join("app/node_modules/a/index.js"), 300_000);
        write(&root.join("app/package.json"), 10);
        write(&root.join("app/pnpm-lock.yaml"), 10);
        write(&root.join("notes.txt"), 20_000);
        let home = Home::at(dir.path().join("data"), dir.path().join("config"));
        (dir, root, home)
    }

    #[test]
    fn a_folder_is_told_to_a_person_and_to_a_program() {
        let (_dir, root, home) = fixture();
        let (mut output, out, _) = printed();
        assert_eq!(run(&of(root.clone()), Some(&home), &mut output), Ok(Done::Whole));
        let text = out.text();
        assert!(text.contains("app") && text.contains("notes.txt"), "{text}");
        assert!(text.contains("Development"), "{text}");

        let (mut output, out, _) = printed();
        let asked = Scan {
            json: true,
            ..of(root.clone())
        };
        run(&asked, Some(&home), &mut output).expect("scanned");
        let report: serde_json::Value = serde_json::from_str(&out.text()).expect("one JSON document");
        assert_eq!(report["root"]["size"]["logical"], 320_020);
        assert_eq!(report["root"]["children"][0]["name"], "app");
        assert!(!home.data().exists(), "a scan keeps nothing");
    }

    #[test]
    fn a_picture_written_is_read_back_as_the_folder_was() {
        let (dir, root, home) = fixture();
        let file = dir.path().join("disk.midx");
        let (mut output, live, aside) = printed();
        let asked = Scan {
            json: true,
            out: vec![file.clone()],
            depth: Some(3),
            ..of(root.clone())
        };
        run(&asked, Some(&home), &mut output).expect("written");
        assert!(aside.text().contains("disk.midx"), "said beside the answer, not in it");

        // The folder is gone, as it is for whoever the file was sent to.
        std::fs::remove_dir_all(&root).expect("remove");
        let (mut output, back, _) = printed();
        let asked = Scan {
            json: true,
            depth: Some(3),
            ..of(file.clone())
        };
        run(&asked, Some(&home), &mut output).expect("read back");
        let read = |text: &str| serde_json::from_str::<serde_json::Value>(text).expect("JSON");
        let (live, back) = (read(&live.text()), read(&back.text()));
        for key in ["root", "consumers", "at", "readAt", "skipped"] {
            assert_eq!(live[key], back[key], "{key}");
        }
        assert!(back["space"].is_null() && back["tookMs"].is_null());

        let (mut output, out, _) = printed();
        run(&of(file), Some(&home), &mut output).expect("read back");
        assert!(out.text().contains("A picture from") && out.text().contains("taken today"), "{}", out.text());
    }

    #[test]
    fn a_picture_is_not_written_under_a_name_that_promises_something_else() {
        let (dir, root, home) = fixture();
        let good = dir.path().join("disk.csv");
        let file = dir.path().join("disk.xlsx");
        let (mut output, out, _) = printed();
        let asked = Scan {
            out: vec![good.clone(), file.clone()],
            ..of(root)
        };
        let why = run(&asked, Some(&home), &mut output).expect_err("refused");
        assert!(why.contains("disk.xlsx") && why.contains(".csv"), "{why}");
        assert!(!good.exists() && !file.exists() && out.text().is_empty(), "before anything is read");
    }

    #[test]
    fn what_is_searched_lists_more_than_what_is_read_unless_told() {
        let (dir, root, home) = fixture();
        let in_a_file = |extension: &str| dir.path().join(format!("disk.{extension}"));
        let asked = |top, depth| Scan {
            out: ["csv", "json", "md"].map(in_a_file).to_vec(),
            markdown: true,
            top,
            depth,
            ..of(root.clone())
        };
        let read = |extension| std::fs::read_to_string(in_a_file(extension)).expect("written");

        let (mut output, out, aside) = printed();
        run(&asked(None, None), Some(&home), &mut output).expect("written");
        assert!(
            out.text().starts_with("**What fills ") && !out.text().contains("node_modules/a"),
            "{}",
            out.text()
        );
        assert_eq!(aside.text().lines().count(), 3, "{}", aside.text());
        let json: serde_json::Value = serde_json::from_str(&read("json")).expect("JSON");
        let app = &json["root"]["children"][0];
        assert_eq!(app["children"][0]["children"][0]["name"], "a", "three levels down");
        assert!(app["children"][0]["children"][0]["children"].is_null(), "and no further");
        assert!(read("csv").contains("node_modules"), "{}", read("csv"));
        assert_eq!(read("md"), out.text(), "a text is read, in a file as on a screen");

        let (mut output, _, _) = printed();
        run(&asked(Some(1), Some(1)), Some(&home), &mut output).expect("written again");
        assert_eq!(
            read("csv").lines().count(),
            4,
            "the heading, the folder, one entry and the rest: {}",
            read("csv")
        );
    }

    #[test]
    fn what_is_not_there_or_not_an_index_is_said() {
        let (dir, _, home) = fixture();
        let (mut output, _, _) = printed();
        assert!(run(&of(dir.path().join("nowhere")), Some(&home), &mut output).is_err());
        write(&dir.path().join("broken.midx"), 100);
        let why = run(&of(dir.path().join("broken.midx")), Some(&home), &mut output).expect_err("not an index");
        assert!(why.contains("does not read as an index"), "{why}");
    }

    #[test]
    fn the_rest_of_a_level_is_one_line() {
        let dir = tempfile::tempdir().expect("tempdir");
        for at in 1..=5 {
            write(&dir.path().join(format!("{at}.bin")), at * 10_000);
        }
        let home = Home::at(dir.path().join("data"), dir.path().join("config"));
        let (mut output, out, _) = printed();
        run(
            &Scan {
                top: Some(2),
                ..of(dir.path().to_path_buf())
            },
            Some(&home),
            &mut output,
        )
        .expect("scanned");
        assert!(out.text().contains("5.bin") && out.text().contains("3 more"), "{}", out.text());
        assert!(!out.text().contains("1.bin"), "{}", out.text());
    }
}
