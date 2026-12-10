//! A finding from the moment a rule names it to the line in the log that says
//! it went: what every door onto midda does with one.
//!
//! [`crate::rules`] say which entries of a tree can go. Between that and an
//! entry deleted are four steps, and they are the same whether a person picks
//! from a list in the window or a scheduled task names a rule:
//!
//! 1. [`settle`] asks the files what only they can say - whether a shortcut's
//!    target is there, what of a working copy its remote has - and leaves out
//!    what turned out to be part of another finding.
//! 2. [`describe`] says what one is: what it frees, how careful to be, what
//!    brings it back. One shape for every door, so a script reads what the
//!    window shows.
//! 3. [`Going::of`] works out what goes before anything does: the entries
//!    themselves, which way each goes, what the log will say.
//! 4. [`Going::take`] takes it, and [`Going::written`] is the line for the
//!    log of deletions, with what went as measured by reading it again.
//!
//! What is between the steps is the door's: holding a tree other threads
//! read, asking a person, stopping half way.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::checks::{self, Check, Kept, Machine, Seen};
use crate::delete::{self, Removed, Way};
use crate::deletions::Deletion;
use crate::platform::epoch_millis;
use crate::rules::{Finding, Goes, Group, Risk, RuleSet, Survey};
use crate::scanner::Progress;
use crate::size::Size;
use crate::tree::{NodeId, Tree};

/// A finding, with what its check saw - or what its rule tells of it - when
/// there is anything.
pub type Settled = (Finding, Option<Seen>);

/// Every finding of `survey`: the ones a rule names outright, and those of
/// the waiting ones their checks make findings. Reads files, and asks this
/// computer what is installed; changes nothing. What a check saw is kept in
/// `kept` and asked again only of a file that changed.
///
/// Of a tree of this machine's disk, read here. The checks open the paths
/// the tree names: asked of a tree read on another machine, they would
/// answer about whatever is at those paths on this one. Of such a tree the
/// findings a rule names outright are [`unchecked`].
#[must_use]
pub fn settle(rules: &RuleSet, survey: &Survey, kept: &mut Kept) -> Vec<Settled> {
    let mut machine: Option<Machine> = None;
    let checked = kept.settle(rules, &survey.waiting, &mut |entry| match &entry.check {
        // The programs installed are read once, by the first installer that
        // is asked, for every one after it.
        Check::Installer => checks::ask(entry, machine.get_or_insert_with(Machine::read)),
        _ => checks::ask(entry, &Machine::default()),
    });
    let mut said: HashMap<NodeId, Seen> = kept
        .tell(&survey.told, &mut |entry| checks::tell(&entry.path, entry.about))
        .into_iter()
        .collect();
    // A working copy a check made a finding is one thing: what was found in
    // it goes with it, and is not listed beside it.
    let swallowed = survey.swallowed(&checked);
    survey
        .findings
        .iter()
        .filter(|finding| !swallowed.contains(&finding.id))
        .map(|finding| (*finding, said.remove(&finding.id)))
        .chain(
            checked
                .into_iter()
                .filter(|(finding, _)| !swallowed.contains(&finding.id))
                .map(|(finding, seen)| (finding, Some(seen))),
        )
        .collect()
}

/// The findings of `survey` no file has to be asked about: all there is to
/// say of a tree whose files are somewhere else. The entries that wait for a
/// check are not among them - whether they are findings at all is what
/// nobody here can say - and are `survey.waiting`, for a door to count.
#[must_use]
pub fn unchecked(survey: &Survey) -> Vec<Settled> {
    survey.findings.iter().map(|finding| (*finding, None)).collect()
}

/// What one finding is, in words and figures: the shape every door gives it
/// out in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Described {
    /// Where it is: for a folder that is emptied, the folder.
    pub path: String,
    /// Which rule found it, and what the rule calls what it found.
    pub rule: String,
    pub name: String,
    pub group: Group,
    pub risk: Risk,
    /// What brings it back, when one command does.
    pub command: Option<String>,
    /// What it is, how it comes back and what is lost.
    pub explain: String,
    /// What else the reader is told of this one: what its check saw, or how
    /// much of the folder goes.
    pub detail: Option<String>,
    /// Whether it is a file, a folder, or what is in a folder that goes.
    pub goes: Goes,
    pub folder: bool,
    /// What the tree counts for what goes.
    pub holds: Size,
    /// What deleting it would give back: what it holds less the files with
    /// a name somewhere else.
    pub frees: Size,
    /// How many entries go.
    pub entries: u64,
    /// When anything that goes was last written, in milliseconds since the
    /// Unix epoch.
    pub subtree_modified: Option<i64>,
    /// The cache's own cleanup, when it has one.
    pub cleanup: Option<OwnCleanup>,
    /// How it goes unless the reader says otherwise: for good when it comes
    /// back as it was, into the Recycle Bin when it may not.
    pub way: Way,
    /// Why it cannot go to the Recycle Bin, when it cannot: it is in the bin
    /// already, or its volume has none.
    pub bin_refused: Option<String>,
}

/// A cache's own cleanup, as it is offered before the tool is asked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OwnCleanup {
    /// The command with the first of the tools: `pnpm store prune`.
    pub line: String,
    /// What it does.
    pub explain: String,
}

/// Says what `settled` is. `bin_refused` is why it cannot go to the Recycle
/// Bin ([`delete::bin_refused`]): asked by the door, which knows whether the
/// tree is of a disk that is here to be asked.
///
/// # Panics
///
/// If the finding came from another set or another tree.
#[must_use]
pub fn describe(tree: &Tree, rules: &RuleSet, settled: &Settled, bin_refused: Option<String>) -> Described {
    let (finding, seen) = settled;
    let rule = rules.rule_of(finding);
    let restore = rules.restore_of(finding);
    Described {
        path: tree.path_of(finding.id).to_string_lossy().into_owned(),
        rule: rule.id.clone(),
        name: rule.name.clone(),
        group: finding.group,
        risk: restore.risk,
        command: rules.command_of(finding, seen.as_ref()),
        explain: restore.explain.clone(),
        detail: rules.detail(finding, seen.as_ref()),
        goes: finding.goes,
        folder: tree.node(finding.id).is_directory(),
        holds: finding.holds,
        frees: finding.frees,
        entries: finding.entries,
        subtree_modified: finding.newest.and_then(epoch_millis),
        cleanup: rule.cleanup.as_ref().map(|cleanup| OwnCleanup {
            line: cleanup.line(),
            explain: cleanup.explain.clone(),
        }),
        way: Way::of_entry(restore.risk, bin_refused.is_none()),
        bin_refused,
    }
}

/// One finding about to go, worked out before anything does.
#[derive(Debug, Clone)]
pub struct Going {
    pub finding: Finding,
    pub path: PathBuf,
    pub way: Way,
    /// What goes, and what each reads as.
    pub entries: Vec<(PathBuf, u64)>,
    /// What the rule calls it, which rule, and what it says of getting it
    /// back: what the log keeps.
    pub name: String,
    pub rule: String,
    pub risk: Risk,
    pub command: Option<String>,
    pub explain: String,
}

impl Going {
    /// What deleting `settled` `way` takes, worked out from `tree` as it is
    /// at `now`.
    ///
    /// # Errors
    ///
    /// When it is to go to the Recycle Bin and cannot: never deleted for
    /// good instead.
    ///
    /// # Panics
    ///
    /// If the finding came from another set or another tree.
    pub fn of(tree: &Tree, rules: &RuleSet, settled: &Settled, way: Way, now: SystemTime) -> Result<Self, String> {
        let (finding, seen) = settled;
        let path = tree.path_of(finding.id);
        if way == Way::RecycleBin
            && let Some(why) = delete::bin_refused(&path)
        {
            return Err(format!("{} cannot go to the Recycle Bin: {why}", path.display()));
        }
        let rule = rules.rule_of(finding);
        let restore = rules.restore_of(finding);
        Ok(Self {
            finding: *finding,
            entries: rules
                .going(tree, finding, now)
                .into_iter()
                .map(|entry| (tree.path_of(entry), tree.node(entry).size.logical))
                .collect(),
            path,
            way,
            name: rule.name.clone(),
            rule: rule.id.clone(),
            risk: restore.risk,
            command: rules.command_of(finding, seen.as_ref()),
            explain: restore.explain.clone(),
        })
    }

    /// Takes it, its way. Stops after the entry in hand when `progress` is
    /// cancelled.
    #[must_use]
    pub fn take(&self, progress: &Progress) -> Removed {
        delete::take(&self.entries, self.way, progress)
    }

    /// The line for the log: what was `removed` at `at`, with what the entry
    /// held `before` and holds `after`, read again.
    #[must_use]
    pub fn written(&self, removed: &Removed, before: Size, after: Size, at: SystemTime) -> Deletion {
        Deletion {
            at: epoch_millis(at).unwrap_or_default(),
            path: self.path.to_string_lossy().into_owned(),
            name: self.name.clone(),
            rule: self.rule.clone(),
            risk: self.risk,
            way: self.way,
            goes: self.finding.goes,
            held: before.allocated,
            gone: gone(before, after).allocated,
            left: removed.left.iter().map(|kept| kept.entries).sum(),
            command: self.command.clone(),
            // The command runs beside what it makes again.
            run_in: self
                .command
                .as_ref()
                .and_then(|_| self.path.parent())
                .map(|folder| folder.to_string_lossy().into_owned()),
            explain: self.explain.clone(),
        }
    }
}

/// What went between two readings of one entry.
#[must_use]
pub const fn gone(before: Size, after: Size) -> Size {
    Size {
        logical: before.logical.saturating_sub(after.logical),
        allocated: before.allocated.saturating_sub(after.allocated),
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::scanner::Scanner as _;
    use crate::walk::WalkScanner;

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("create");
        std::fs::write(path, text).expect("write");
    }

    fn scanned(root: &Path) -> Tree {
        WalkScanner::new().scan(root, &Progress::new()).expect("scan")
    }

    /// A rule whose check has to read a file, and one that needs none.
    const RULES: &str = r#"
[[rule]]
id = "made"
name = "Made"
group = "build"
paths = ["made"]
[[rule.restore]]
risk = "safe"
command = "make"
explain = "Made again."

[[rule]]
id = "marked"
name = "Marked"
group = "caches"
paths = ["cache"]
[rule.marker]
file = "TAG"
starts = "Signature"
[[rule.restore]]
risk = "caution"
explain = "Filled again."
"#;

    #[test]
    fn a_tree_of_another_machine_is_not_settled_by_this_ones_files() {
        let dir = tempfile::tempdir().expect("tempdir");
        write(&dir.path().join("a/made/x"), "xxxx");
        write(&dir.path().join("b/cache/TAG"), "Signature: 1");
        let rules = RuleSet::parse(RULES).unwrap_or_else(|why| panic!("the rules read: {why}"));
        let tree = scanned(dir.path());
        let survey = rules.survey(&tree);

        let here = settle(&rules, &survey, &mut Kept::default());
        assert_eq!(here.len(), 2, "the file says the cache is one");
        let there = unchecked(&survey);
        let named: Vec<&str> = there.iter().map(|(finding, _)| rules.rule_of(finding).id.as_str()).collect();
        assert_eq!(named, ["made"], "nobody here can say what the other is");
        assert_eq!(survey.waiting.len(), 1, "and it can be counted");
    }

    #[test]
    fn what_goes_is_worked_out_taken_and_written_down() {
        let dir = tempfile::tempdir().expect("tempdir");
        write(&dir.path().join("a/made/x"), "xxxx");
        write(&dir.path().join("a/source"), "kept");
        let rules = RuleSet::parse(RULES).expect("the rules read");
        let tree = scanned(dir.path());
        let settled = settle(&rules, &rules.survey(&tree), &mut Kept::default());
        let described = describe(&tree, &rules, &settled[0], None);
        assert_eq!((described.rule.as_str(), described.way), ("made", Way::ForGood));
        assert_eq!(described.command.as_deref(), Some("make"));

        let now = SystemTime::now();
        let going = Going::of(&tree, &rules, &settled[0], described.way, now).expect("for good");
        let removed = going.take(&Progress::new());
        assert!(removed.whole());
        assert!(!dir.path().join("a/made").exists() && dir.path().join("a/source").exists());
        let before = Size { logical: 4, allocated: 4096 };
        let line = going.written(&removed, before, Size::zero(), now);
        assert_eq!((line.held, line.gone, line.left), (4096, 4096, 0));
        assert_eq!(line.run_in.as_deref(), Some(dir.path().join("a").to_string_lossy().as_ref()), "run beside it");
    }
}
