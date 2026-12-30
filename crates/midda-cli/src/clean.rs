//! `midda clean`: delete what the rules find, the way the window does.
//!
//! The same findings, the same two ways, the same log (ADR 0018). What is
//! different is who is there. A person at a terminal is shown the list and
//! asked; a script is not, so it has to have said `--yes` - and where nobody
//! can answer and nothing was said, nothing is deleted. A rules file of the
//! reader's that does not read stops a cleaning too: what it says may be that
//! something is kept.

use std::time::{Duration, SystemTime};

use midda_core::checks::Kept;
use midda_core::delete::{self, Removed, Way};
use midda_core::deletions::Log;
use midda_core::findings::{self, Described, Going, Settled};
use midda_core::home::Home;
use midda_core::platform::real_path;
use midda_core::rules::{Goes, own};
use midda_core::{Index, Progress, Risk, RuleSet, Size, Tree, words};
use serde::Serialize;

use crate::output::{Output, right};
use crate::{Clean, Done, interrupt, progress, scan};

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// What a cleaning found and did, as one document.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Answer {
    root: String,
    /// Nothing was deleted, because only looking was asked for.
    dry_run: bool,
    /// What goes or went, the most freed first.
    entries: Vec<Line>,
    /// What was asked for and is not among them, and why.
    held_back: Vec<HeldBack>,
    /// What deleting the entries gives back: at once, and once the Recycle
    /// Bin is emptied.
    frees: Size,
    bins: Size,
    /// What was measured to have gone, when something was deleted: for good,
    /// and into the bin.
    freed: Size,
    binned: Size,
    /// It was stopped before the end.
    stopped: bool,
    /// Why the log of deletions could not be written, when it could not.
    unlogged: Option<String>,
}

/// One entry that goes.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Line {
    #[serde(flatten)]
    described: Described,
    /// What became of it; `null` when nothing was tried: in a dry run, and
    /// for what was left when the cleaning was stopped.
    done: Option<Gone>,
}

/// What became of one entry.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Gone {
    removed: Removed,
    /// What it held before and holds now, read again.
    before: Size,
    after: Size,
}

/// One entry asked for that does not go.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct HeldBack {
    #[serde(flatten)]
    described: Described,
    why: String,
}

/// Finds what can go in the folder asked about, says it, and deletes it when
/// told to.
pub fn run(asked: &Clean, home: Option<&Home>, output: &mut Output) -> Result<Done, String> {
    if !asked.dry_run && !asked.yes && (asked.json || !output.attended()) {
        return Err("there is nobody here to ask: --dry-run says what would go, --yes deletes it".to_owned());
    }
    let home = home.ok_or_else(|| "this account has no folder for midda to read your rules from and keep its log in".to_owned())?;
    let rules = rules_of(home, asked.dry_run, output)?;
    let wanted = named(&rules, &asked.rules)?;

    let mut index = scan::read(&real_path(&asked.path), output)?;
    let now = SystemTime::now();
    let settled = findings::settle(&rules, &rules.survey_at(index.tree(), now), &mut Kept::default());
    let (plan, mut answer) = chosen(index.tree(), &rules, &settled, &wanted, asked, now)?;

    if !asked.json {
        tell_found(&answer, output);
    }
    if asked.dry_run || plan.is_empty() {
        if asked.json {
            output.json(&answer);
        }
        return Ok(Done::Whole);
    }
    if !asked.yes && !agreed(&answer, output) {
        output.line("Nothing was deleted.");
        return Ok(Done::Whole);
    }

    let whole = take_all(&mut index, &plan, &home.deletions(), &mut answer, output);
    if asked.json {
        output.json(&answer);
    } else {
        tell_done(&answer, output);
    }
    Ok(if whole { Done::Whole } else { Done::InPart })
}

/// The reader's own rules with midda's. One of theirs that does not read
/// could have kept something, so nothing is deleted without it: in a dry run
/// it is said, and the list is what would go if it kept nothing.
fn rules_of(home: &Home, dry_run: bool, output: &mut Output) -> Result<RuleSet, String> {
    let folder = home.rules();
    let mut refused: Vec<String> = Vec::new();
    // A folder that is not there holds no rules; one that cannot be listed
    // holds nobody knows what.
    if let Err(error) = std::fs::read_dir(&folder)
        && error.kind() != std::io::ErrorKind::NotFound
    {
        refused.push(format!("your rules in {} cannot be listed: {error}", folder.display()));
    }
    let (rules, files) = own::load(&folder);
    refused.extend(files.into_iter().filter_map(|file| {
        file.refused
            .map(|why| format!("your rules file {} does not read: {why}", folder.join(file.name).display()))
    }));
    match refused.first() {
        None => Ok(rules),
        Some(_) if dry_run => {
            for why in refused {
                output.aside(&format!("midda: {why}"));
            }
            Ok(rules)
        }
        Some(why) => Err(format!("{why}. It may keep something, so nothing is deleted until it does.")),
    }
}

/// The ids of the rules `names` name, each by its id or by what it calls what
/// it finds: `node-modules` and `node_modules` are one rule, and "Yarn cache"
/// is two.
fn named(rules: &RuleSet, names: &[String]) -> Result<Vec<String>, String> {
    let mut ids = Vec::new();
    for name in names.iter().map(|name| name.trim()).filter(|name| !name.is_empty()) {
        let before = ids.len();
        ids.extend(
            rules
                .rules()
                .iter()
                .filter(|rule| rule.id.eq_ignore_ascii_case(name) || rule.name.eq_ignore_ascii_case(name))
                .map(|rule| rule.id.clone()),
        );
        if ids.len() == before {
            let known: Vec<&str> = rules.rules().iter().map(|rule| rule.id.as_str()).collect();
            return Err(format!("no rule is called {name}. There are: {}", known.join(", ")));
        }
    }
    if ids.is_empty() && !names.is_empty() {
        // `--rules ""`, from a script whose variable was empty: read as no
        // rule named, it would clean everything.
        return Err("--rules names no rule".to_owned());
    }
    Ok(ids)
}

/// What of `settled` goes, worked out before anything does, the most freed
/// first; and the answer so far.
fn chosen(tree: &Tree, rules: &RuleSet, settled: &[Settled], wanted: &[String], asked: &Clean, now: SystemTime) -> Result<(Vec<Going>, Answer), String> {
    let mut answer = Answer {
        root: tree.root_path().to_string_lossy().into_owned(),
        dry_run: asked.dry_run,
        entries: Vec::new(),
        held_back: Vec::new(),
        frees: Size::zero(),
        bins: Size::zero(),
        freed: Size::zero(),
        binned: Size::zero(),
        stopped: false,
        unlogged: None,
    };
    let mut plan = Vec::new();
    let mut settled: Vec<&Settled> = settled.iter().collect();
    settled.sort_by(|(a, _), (b, _)| b.frees.allocated.cmp(&a.frees.allocated).then_with(|| tree.scan_order(a.id, b.id)));
    for one in settled {
        let mut described = findings::describe(tree, rules, one, delete::bin_refused(&tree.path_of(one.0.id)));
        // Named rules are all that was asked for; otherwise what comes back
        // as it was is. What is neither is not held back: nobody asked.
        let asked_for = if wanted.is_empty() {
            described.risk == Risk::Safe
        } else {
            wanted.contains(&described.rule)
        };
        if !asked_for {
            continue;
        }
        if let Some(why) = held(one, &described, asked, now) {
            answer.held_back.push(HeldBack { described, why });
            continue;
        }
        if asked.for_good {
            described.way = Way::ForGood;
        }
        plan.push(Going::of(tree, rules, one, described.way, now)?);
        match described.way {
            Way::ForGood => answer.frees.add(described.frees),
            Way::RecycleBin => answer.bins.add(described.frees),
        }
        answer.entries.push(Line { described, done: None });
    }
    Ok((plan, answer))
}

/// Why an entry asked for does not go, when it does not.
fn held(one: &Settled, described: &Described, asked: &Clean, now: SystemTime) -> Option<String> {
    if let Some(days) = asked.older_than {
        let Some(newest) = one.0.newest else {
            return Some("when it was last written to is not known".to_owned());
        };
        // A moment still to come is no age at all.
        if now.duration_since(newest).unwrap_or(Duration::ZERO) < DAY * days {
            return Some(format!("written to in the last {days} {}", if days == 1 { "day" } else { "days" }));
        }
    }
    // What may not come back goes to the bin, or stays: for good is a word of
    // its own, as it is a question of its own in the window.
    match &described.bin_refused {
        Some(why) if described.risk == Risk::Caution && !asked.for_good => {
            Some(format!("it may not come back, and cannot go to the Recycle Bin: {why}. --for-good deletes it"))
        }
        _ => None,
    }
}

/// Prints what goes, and what was held back.
fn tell_found(answer: &Answer, output: &mut Output) {
    if answer.entries.is_empty() {
        output.line(&format!("Nothing to clean in {}.", answer.root));
    }
    for line in &answer.entries {
        let described = &line.described;
        let goes = match described.goes {
            Goes::Whole => "",
            Goes::Contents { .. } => " (what is in it)",
        };
        let way = match described.way {
            Way::ForGood => "for good",
            Way::RecycleBin => "to the Recycle Bin",
        };
        output.line(&format!("{}  {}{goes}", right(&words::bytes(described.frees.allocated), 8), described.path));
        let back = described
            .command
            .as_ref()
            .map_or_else(String::new, |command| format!(", comes back with: {command}"));
        output.line(&format!("{}  {} [{}], {way}{back}", right("", 8), described.name, described.rule));
    }
    if !answer.held_back.is_empty() {
        output.line("");
        output.line("Left alone:");
        for held in &answer.held_back {
            output.line(&format!(
                "{}  {}: {}",
                right(&words::bytes(held.described.frees.allocated), 8),
                held.described.path,
                held.why
            ));
        }
    }
    if !answer.entries.is_empty() {
        output.line("");
        output.line(&format!("{}.", sums(answer)));
    }
}

/// How many go, and what that gives back and when.
fn sums(answer: &Answer) -> String {
    let binned = answer.entries.iter().filter(|line| line.described.way == Way::RecycleBin).count();
    let for_good = answer.entries.len() - binned;
    let mut parts = Vec::new();
    if for_good > 0 {
        parts.push(format!(
            "{} for good, up to {} back",
            words::count(for_good as u64),
            words::bytes(answer.frees.allocated)
        ));
    }
    if binned > 0 {
        parts.push(format!(
            "{} to the Recycle Bin, {} once it is emptied",
            words::count(binned as u64),
            words::bytes(answer.bins.allocated)
        ));
    }
    parts.join("; ")
}

/// Asks whoever is there. What may not come back, going for good, is asked
/// about a second time, as the window does.
fn agreed(answer: &Answer, output: &mut Output) -> bool {
    let yes = |answer: &str| matches!(answer, "y" | "yes");
    if !yes(&output.ask("Delete them? [y/N]")) {
        return false;
    }
    let careful = answer
        .entries
        .iter()
        .filter(|line| line.described.way == Way::ForGood && line.described.risk == Risk::Caution)
        .count();
    careful == 0
        || yes(&output.ask(&format!(
            "{} of them may not come back as they were, and nothing restores them. Delete for good? [y/N]",
            words::count(careful as u64)
        )))
}

/// Takes each of `plan`, reads it again, writes it to `log` and into
/// `answer`. Whether everything went, and is written down.
fn take_all(index: &mut Index, plan: &[Going], log: &Log, answer: &mut Answer, output: &Output) -> bool {
    let progress = Progress::new();
    interrupt::stops(&progress);
    let _line = progress::Line::of(&progress, output.attended(), |progress| progress::said(progress, "Deleting"));
    for (going, line) in plan.iter().zip(&mut answer.entries) {
        if progress.cancelled() {
            answer.stopped = true;
            break;
        }
        let before = held_at(index, going);
        let removed = going.take(&progress);
        // Read again at once: the answer and the log say what went as
        // measured, not what was meant to go.
        let observed = index.read_again(&going.path);
        index.apply(observed);
        let after = held_at(index, going);
        let gone = findings::gone(before, after);
        match going.way {
            Way::ForGood => answer.freed.add(gone),
            Way::RecycleBin => answer.binned.add(gone),
        }
        if removed.any()
            && let Err(error) = log.write(&going.written(&removed, before, after, SystemTime::now()))
        {
            answer.unlogged.get_or_insert_with(|| error.to_string());
        }
        answer.stopped |= removed.stopped;
        line.done = Some(Gone { removed, before, after });
        if answer.stopped {
            break;
        }
    }
    !answer.stopped && answer.unlogged.is_none() && answer.entries.iter().all(|line| line.done.as_ref().is_some_and(|done| done.removed.whole()))
}

/// What the entry of `going` holds in `index` now: nothing, once it is gone.
fn held_at(index: &Index, going: &Going) -> Size {
    let tree = index.tree();
    index
        .below_root(&going.path)
        .and_then(|names| names.iter().try_fold(midda_core::ROOT, |at, name| tree.child(at, name)))
        .map_or_else(Size::zero, |id| tree.node(id).size)
}

/// Prints what was done: what came back, and what stayed and why.
fn tell_done(answer: &Answer, output: &mut Output) {
    let mut parts = Vec::new();
    if answer.freed.allocated > 0 || answer.binned.allocated == 0 {
        parts.push(format!("{} freed", words::bytes(answer.freed.allocated)));
    }
    if answer.binned.allocated > 0 {
        parts.push(format!("{} moved to the Recycle Bin", words::bytes(answer.binned.allocated)));
    }
    output.line(&format!("{}.", parts.join(", ")));
    for line in &answer.entries {
        let Some(done) = &line.done else {
            continue;
        };
        for kept in &done.removed.left {
            let first = kept.first.as_ref().map_or_else(String::new, |first| format!(": {first}"));
            output.line(&format!(
                "{}: {} {} stayed, {}{first}",
                line.described.path,
                words::count(kept.entries),
                if kept.entries == 1 { "entry" } else { "entries" },
                kept.why.says()
            ));
        }
    }
    if answer.stopped {
        let untried = answer.entries.iter().filter(|line| line.done.is_none()).count();
        output.line(&format!("Stopped, with {} not touched.", words::count(untried as u64)));
    }
    if let Some(why) = &answer.unlogged {
        output.line(&format!("The log of deletions could not be written: {why}"));
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::*;
    use crate::output::tests::printed;

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("create");
        std::fs::write(path, text).expect("write");
    }

    /// Two projects that come back as they were, one whose `node_modules`
    /// may not, and a home nobody else has.
    struct Fixture {
        dir: tempfile::TempDir,
        home: Home,
    }

    impl Fixture {
        fn new() -> Self {
            let dir = tempfile::tempdir().expect("tempdir");
            let root = dir.path().join("work");
            write(&root.join("app/package.json"), "{}");
            write(&root.join("app/pnpm-lock.yaml"), "x");
            write(&root.join("app/node_modules/a/index.js"), &"x".repeat(30_000));
            write(&root.join("tool/Cargo.toml"), "x");
            write(&root.join("tool/target/debug/tool.exe"), &"x".repeat(50_000));
            write(&root.join("loose/package.json"), "{}");
            write(&root.join("loose/node_modules/b/index.js"), &"x".repeat(20_000));
            let home = Home::at(dir.path().join("data"), dir.path().join("config"));
            Self { dir, home }
        }

        fn root(&self) -> PathBuf {
            self.dir.path().join("work")
        }

        fn asked(&self) -> Clean {
            Clean {
                path: self.root(),
                rules: Vec::new(),
                older_than: None,
                dry_run: false,
                yes: false,
                for_good: false,
                json: true,
            }
        }

        fn there(&self, path: &str) -> bool {
            self.root().join(path).exists()
        }

        fn run(&self, asked: &Clean) -> (Result<Done, String>, serde_json::Value) {
            let (mut output, out, _) = printed();
            let done = run(asked, Some(&self.home), &mut output);
            (done, serde_json::from_str(&out.text()).unwrap_or_default())
        }
    }

    fn rules_in(answer: &serde_json::Value, key: &str) -> Vec<String> {
        let mut rules: Vec<String> = answer[key]
            .as_array()
            .expect("a list")
            .iter()
            .map(|line| line["rule"].as_str().expect("a rule").to_owned())
            .collect();
        rules.sort();
        rules
    }

    #[test]
    fn looking_deletes_nothing_and_says_what_would_go() {
        let fixture = Fixture::new();
        let (done, answer) = fixture.run(&Clean {
            dry_run: true,
            ..fixture.asked()
        });
        assert_eq!(done, Ok(Done::Whole));
        assert_eq!(rules_in(&answer, "entries"), ["cargo-target", "node-modules"], "what comes back as it was");
        assert!(answer["dryRun"] == true && answer["entries"][0]["done"].is_null());
        assert!(answer["frees"]["logical"] == 80_000 && answer["freed"]["logical"] == 0);
        assert!(fixture.there("app/node_modules") && fixture.there("tool/target"));
        assert!(!fixture.home.deletions().path().exists());
    }

    #[test]
    fn nobody_to_ask_and_nothing_said_deletes_nothing() {
        let fixture = Fixture::new();
        for json in [true, false] {
            let (done, _) = fixture.run(&Clean { json, ..fixture.asked() });
            let why = done.expect_err("refused");
            assert!(why.contains("--dry-run") && why.contains("--yes"), "{why}");
        }
        assert!(fixture.there("app/node_modules") && fixture.there("tool/target"));
    }

    #[test]
    fn what_is_told_to_go_goes_and_is_written_in_the_windows_own_log() {
        let fixture = Fixture::new();
        let (done, answer) = fixture.run(&Clean {
            yes: true,
            rules: vec!["node_modules".to_owned()],
            older_than: None,
            for_good: true,
            ..fixture.asked()
        });
        assert_eq!(done, Ok(Done::Whole), "{answer}");
        assert!(!fixture.there("app/node_modules") && !fixture.there("loose/node_modules"));
        assert!(fixture.there("tool/target"), "its rule was not named");
        assert!(fixture.there("app/pnpm-lock.yaml"), "what it comes back from");
        assert_eq!(answer["freed"]["logical"], 50_000, "measured");
        assert_eq!(answer["entries"][0]["done"]["after"]["logical"], 0);

        let log = fixture.home.deletions().read().expect("the log");
        assert_eq!(log.len(), 2);
        let app = log.iter().find(|line| line.path.contains("app")).expect("the app's");
        assert_eq!(app.command.as_deref(), Some("pnpm install"));
        assert!(app.gone > 0 && app.way == Way::ForGood);
    }

    #[test]
    fn what_was_written_to_lately_is_left_when_only_the_old_was_asked_for() {
        let fixture = Fixture::new();
        let old = SystemTime::now() - DAY * 60;
        for path in ["tool/target/debug/tool.exe", "tool/target/debug", "tool/target"] {
            let path = fixture.root().join(path);
            let mut options = std::fs::OpenOptions::new();
            #[cfg(windows)]
            {
                use std::os::windows::fs::OpenOptionsExt as _;
                // A folder is opened with backup semantics, and dated with
                // the right to write its attributes.
                options.access_mode(0x0100).custom_flags(0x0200_0000);
            }
            #[cfg(not(windows))]
            options.read(true);
            options.open(&path).and_then(|file| file.set_modified(old)).expect("dated");
        }
        let (done, answer) = fixture.run(&Clean {
            yes: true,
            older_than: Some(30),
            ..fixture.asked()
        });
        assert_eq!(done, Ok(Done::Whole));
        assert!(!fixture.there("tool/target"), "{answer}");
        assert!(fixture.there("app/node_modules"), "installed today");
        assert_eq!(rules_in(&answer, "heldBack"), ["node-modules"]);
        assert_eq!(answer["heldBack"][0]["why"], "written to in the last 30 days");
    }

    #[test]
    fn what_the_reader_keeps_stays_whichever_door_is_used() {
        let fixture = Fixture::new();
        let kept = midda_core::rules::pattern::written_as_rule(&real_path(&fixture.root().join("tool").join("target")));
        // A path a rule can write has a drive: there is nothing to keep by
        // on a platform without one.
        let Some(kept) = kept else {
            return;
        };
        write(&fixture.home.rules().join(own::KEPT), &format!("[[keep]]\npaths = [\"{kept}\"]\n"));
        let (done, answer) = fixture.run(&Clean {
            yes: true,
            // Not the way the keep is written: through the folder and back.
            path: fixture.root().join("app").join(".."),
            ..fixture.asked()
        });
        assert_eq!(done, Ok(Done::Whole));
        assert!(fixture.there("tool/target"), "{answer}");
        assert!(!fixture.there("app/node_modules"));
    }

    #[test]
    fn a_rules_file_that_does_not_read_stops_a_cleaning() {
        let fixture = Fixture::new();
        write(&fixture.home.rules().join("mine.toml"), "[[keep]\npaths = ");
        let (done, _) = fixture.run(&Clean { yes: true, ..fixture.asked() });
        let why = done.expect_err("refused");
        assert!(why.contains("mine.toml") && why.contains("may keep something"), "{why}");
        assert!(fixture.there("app/node_modules") && fixture.there("tool/target"));

        let (done, answer) = fixture.run(&Clean {
            dry_run: true,
            ..fixture.asked()
        });
        assert_eq!(done, Ok(Done::Whole), "looking is free");
        assert_eq!(rules_in(&answer, "entries").len(), 2);
    }

    #[test]
    fn a_rule_that_is_not_one_cleans_nothing() {
        let fixture = Fixture::new();
        for (rules, said) in [("node-module", "no rule is called node-module"), ("", "names no rule"), (" ", "names no rule")] {
            let (done, _) = fixture.run(&Clean {
                yes: true,
                rules: vec![rules.to_owned()],
                ..fixture.asked()
            });
            let why = done.expect_err("refused");
            assert!(why.contains(said), "{rules:?}: {why}");
        }
        assert!(fixture.there("app/node_modules") && fixture.there("tool/target"));
    }

    #[test]
    fn what_cannot_go_to_the_bin_is_held_back_until_told_for_good() {
        // In a folder named as the bin, where the shell takes nothing more.
        let dir = tempfile::tempdir().expect("tempdir");
        let home = Home::at(dir.path().join("data"), dir.path().join("config"));
        let root = dir.path().join("work");
        write(&root.join("$Recycle.Bin/loose/package.json"), "{}");
        write(&root.join("$Recycle.Bin/loose/node_modules/b/index.js"), "xxxx");
        let modules = root.join("$Recycle.Bin/loose/node_modules");
        let asked = Clean {
            path: root,
            rules: vec!["node-modules".to_owned()],
            older_than: None,
            dry_run: false,
            yes: true,
            for_good: false,
            json: true,
        };
        let (mut output, out, _) = printed();
        assert_eq!(run(&asked, Some(&home), &mut output), Ok(Done::Whole));
        let answer: serde_json::Value = serde_json::from_str(&out.text()).expect("JSON");
        assert!(modules.exists(), "{answer}");
        assert!(answer["heldBack"][0]["why"].as_str().expect("why").contains("--for-good"), "{answer}");

        let (mut output, _, _) = printed();
        assert_eq!(run(&Clean { for_good: true, ..asked }, Some(&home), &mut output), Ok(Done::Whole));
        assert!(!modules.exists());
    }

    #[test]
    fn a_person_reads_where_what_and_how_it_comes_back() {
        let fixture = Fixture::new();
        let (mut output, out, _) = printed();
        let asked = Clean {
            dry_run: true,
            json: false,
            ..fixture.asked()
        };
        run(&asked, Some(&fixture.home), &mut output).expect("looked");
        let text = out.text();
        assert!(text.contains("node_modules [node-modules], for good, comes back with: pnpm install"), "{text}");
        assert!(text.contains("2 for good, up to"), "{text}");
    }
}
