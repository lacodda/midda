//! The engine behind midda: it reads a volume and hands back the tree of what
//! occupies it.
//!
//! Nothing in here knows about a window. The desktop shell calls [`scan`] and
//! reads a [`Tree`]; the command line (`midda-cli`) calls the same thing, and
//! the MCP door will. One core, several doors.
//!
//! # Two numbers, not one
//!
//! Every entry carries both the bytes it reads as and the bytes it occupies,
//! from the first version rather than added later. Folder totals and everything
//! shown are the occupied ones, because someone who opened a disk analyzer came
//! to free space. See [`size`].
//!
//! # And why they differ
//!
//! When the two numbers are far apart there is a reason, and the reason travels
//! with the entry: a cloud placeholder, NTFS compression, a sparse file, or a
//! second name for bytes counted elsewhere. See [`traits`].
//!
//! Shared bytes are the one of those four that is a property of the *scan*
//! rather than of the file: a hard-linked file measured under each of its names
//! is counted as many times as it has them, so [`links`] charges it to one name
//! and marks the rest. Without that pass a package manager's store doubles the
//! volume, invisibly, with every individual number correct.
//!
//! # One folder, two answers
//!
//! The same children come back as an ordered page for a table ([`order`]) and
//! as rectangles for a picture ([`treemap`]). Both orders are decided here, so
//! the list and the map agree about which thing is the big one — and any other
//! door gets the same two answers without a second implementation of either.
//!
//! # Two scanners, one trait
//!
//! [`Scanner`] is the seam between the filesystem walk that works everywhere
//! ([`walk`]) and the read of the NTFS Master File Table that needs elevation
//! and finishes in seconds ([`mft`]). [`scan`] picks the fast one when it can
//! and says which one it used; `tests/scanners_agree.rs` holds the two to the
//! same tree. See `docs/adr/0001-hybrid-scanning.md` and
//! `docs/adr/0006-accelerate-by-relaunching-elevated.md`.
//!
//! # Kept current
//!
//! A scan is a picture of a moment; an [`Index`] keeps it current. Whatever
//! reports a change — the watcher on the folder, the volume's change journal
//! — is reduced to paths, each path is looked at on the volume again, and the
//! tree is made to match ([`fresh`]). Between runs the index is saved and read
//! back before anything else has said a word ([`fresh::store`]). A tree kept up
//! to date and a fresh scan of the same disk are the same arena once laid out
//! again — that is what `tests/fresh.rs` holds them to. See
//! `docs/adr/0009-freshness-without-rescanning.md`.
//!
//! # Moments apart
//!
//! A picture kept current says what is there now; it cannot say what grew.
//! A [`snapshot`] keeps a picture of a moment — the folder as it was last
//! closed, or one the reader took before a cleanup — and [`compare`] sets two
//! pictures side by side: every entry whose size is not what it was, with how
//! much it grew, how much went, and the places it came from, each counted
//! once. See `docs/adr/0010-snapshots-and-comparisons.md`.
//!
//! # Who is eating the disk
//!
//! A tree of a volume's growth is still a question. [`growth`] answers it with
//! a handful of folders — each named as deep as its growth is one sizeable
//! thing, each counted once, with what is left over said as one number — and
//! the pace: so much a day, and how long the free space lasts at it. The same
//! rule reads a comparison and the journal's view of what was written lately.
//! See `docs/adr/0011-who-is-eating-the-disk.md`.
//!
//! # What can go
//!
//! A picture says what is large; [`rules`] say what of it a tool makes again
//! — this `node_modules` comes back with `pnpm install`, that `target` with
//! the next build — how careful to be about it, and how much deleting it
//! would really give back. A package manager's cache is cleaned by the
//! manager's own command, once the manager has said it is the cache found.
//! See `docs/adr/0012-rules-that-explain-themselves.md`.
//!
//! The same rules say what Windows and the reader's downloads leave behind:
//! the Recycle Bin, what nobody wrote to in a temporary folder for a week,
//! crash reports, installers of what is installed, old and unfinished
//! downloads, empty folders and shortcuts to nothing. What only a file can
//! say — where a shortcut points, what an installer installs — [`checks`]
//! reads, away from the tree. See
//! `docs/adr/0016-what-windows-and-downloads-leave-behind.md`.
//!
//! What the reader picks of it, [`delete`] deletes: what comes back as it
//! was for good, since the Recycle Bin would only move it, and what may not
//! into the bin - never deleted instead when the bin will not take it. Every
//! deletion is written down in a [`deletions`] log with how it comes back:
//! the command, and the folder to run it in. See
//! `docs/adr/0018-deleting-what-the-rules-found.md`.
//!
//! # Several doors
//!
//! What the window and the command line both do is here, once. [`findings`]
//! takes a finding from the rule that names it to the line in the log that
//! says it went; [`report`] says what a whole picture says in one document,
//! and [`export`] writes a picture to a file as one, as a table or as text;
//! [`home`] is where midda keeps its log and reads the reader's own rules,
//! whichever door is asked. An index written to a file by one computer is
//! read on another ([`fresh::store::load_file`]) as a picture: looked at, and
//! nothing at its paths here touched. See
//! `docs/adr/0022-a-command-line-and-an-index-that-travels.md`.
//!
//! # Copies
//!
//! What no rule names can still be there twice. [`duplicates`] finds the
//! reader's files of a megabyte or more that hold the same bytes - by
//! length, then by a BLAKE3 hash of the first block and of the whole, with
//! what was read kept between searches - and makes a copy a second name of
//! the file kept, once the two are compared byte for byte: the path stays,
//! the space comes back. Nothing is deleted. See
//! `docs/adr/0021-copies-become-one-file.md`.
//!
//! # The age of the layers
//!
//! A disk lies in layers. [`layers`] says how old they are - a folder's bytes
//! by the age of each file - and which have turned to stone: the largest
//! folders and files nothing has written to for a year, each inside no
//! larger one, adding up to the old bands. One measure of age serves them and
//! the rules' `older`. A fossil kept rather than deleted can be compressed in
//! place ([`compress`]): NTFS compression, with what compresses already or
//! must not be compressed left as it is, and Windows' own files not offered.
//! When a file was last opened is read beside the age, where the volume keeps
//! it. See `docs/adr/0017-the-age-of-the-layers.md`.
//!
//! # What fills the disk
//!
//! "C: is full" asks why. [`consumers`] gives every byte to one consumer -
//! Windows, programs, games, development, browsers, virtual disks, media,
//! documents, or what midda does not recognise - by places the same rules
//! files name, says which folders hold most of each, and tells it as a
//! paragraph a person and an assistant read alike ([`consumers::story`]).
//! See `docs/adr/0014-what-fills-the-disk.md`.
//!
//! ```no_run
//! use midda_core::{Progress, SizeBasis, scan};
//!
//! let progress = Progress::new();
//! let tree = scan(std::path::Path::new("."), &progress)?;
//!
//! for id in tree.children_by_size(midda_core::ROOT, SizeBasis::Allocated) {
//!     let node = tree.node(id);
//!     println!("{:>12}  {}", node.size.allocated, node.name);
//! }
//! # Ok::<(), midda_core::Error>(())
//! ```

pub mod checks;
pub mod compare;
pub mod compress;
pub mod consumers;
pub mod delete;
pub mod deletions;
pub mod duplicates;
pub mod error;
pub mod export;
pub mod findings;
pub mod fresh;
pub mod growth;
pub mod home;
pub mod layers;
pub mod links;
pub mod mft;
pub mod order;
pub mod platform;
pub mod recycled;
pub mod report;
pub mod rules;
pub mod scanner;
pub mod shell;
pub mod size;
pub mod snapshot;
pub mod traits;
pub mod tree;
pub mod treemap;
pub mod vdisk;
pub mod volumes;
pub mod walk;
pub mod words;

pub use compare::{Comparison, Mark, Place, PlaceKind, Totals, compare};
pub use consumers::{Classified, Consumer, Summary};
pub use error::{Error, Result};
pub use fresh::{Applied, Index, JournalPosition, Observed};
pub use growth::{Grower, Growers, Pace};
pub use links::Deduplicated;
pub use mft::{Acceleration, MftScanner, acceleration};
pub use order::{Direction, Sort, SortKey, Span};
pub use platform::FileIdentity;
pub use rules::{Finding, Group, Risk, Rule, RuleSet};
pub use scanner::{Progress, Scanner};
pub use size::{Size, SizeBasis};
pub use snapshot::Snapshot;
pub use traits::Traits;
pub use tree::{Kind, Node, NodeId, ROOT, Skipped, Tree, listing_order};
pub use treemap::{Category, Delta, Layout, Rect, Tile};
pub use walk::WalkScanner;

use std::path::Path;

/// Scans `root` with the fastest scanner that can read it.
///
/// The MFT reader when the process is elevated and `root` is on an NTFS
/// volume, the walk otherwise. Callers are given this rather than a concrete
/// scanner: the choice is the core's to make, and the window should not grow a
/// copy of it. The tree says which one read it ([`Tree::scanned_by`]).
///
/// When the MFT reader was available and failed anyway — a volume it could not
/// open, a table it could not stream — the walk reads the same root and the
/// tree carries the reason ([`Tree::fallback`]). A slower scan is an answer; a
/// scan that failed because a faster way to the same answer did is not.
///
/// `root` is made whole first ([`platform::full_path`]): the tree's own root
/// path is never relative, whatever was given.
///
/// # Errors
///
/// When `root` cannot be read, is not a directory, or the scan was cancelled.
pub fn scan(root: &Path, progress: &Progress) -> Result<Tree> {
    scan_with(&MftScanner::new(), root, progress)
}

/// [`scan`], with the fast scanner given rather than chosen — the seam the
/// fallback is tested through.
fn scan_with(fast: &impl Scanner, root: &Path, progress: &Progress) -> Result<Tree> {
    let root = &*platform::full_path(root);
    let mut fallback = None;
    if fast.available(root) {
        match fast.scan(root, progress) {
            Ok(tree) => return Ok(tree),
            // The root itself is the problem, or the reader asked to stop:
            // the walk would only say the same thing slower.
            Err(error @ (Error::Cancelled | Error::Unreadable { .. } | Error::NotADirectory(_))) => return Err(error),
            Err(error) => {
                fallback = Some(format!("the {} scanner could not read this volume: {error}", fast.name()));
                progress.restart();
            }
        }
    }

    let mut tree = WalkScanner::new().scan(root, progress)?;
    if let Some(reason) = fallback {
        tree.record_fallback(reason);
    }
    Ok(tree)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_front_door_scans() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        std::fs::write(dir.path().join("one.bin"), vec![b'x'; 128]).expect("write");

        let progress = Progress::new();
        let tree = scan(dir.path(), &progress).expect("the scan succeeds");
        assert_eq!(tree.root().size.logical, 128);
    }

    #[test]
    fn a_root_given_with_dots_in_it_is_kept_up_to_date() {
        // The paths a tree hands out are asked about verbatim, where `..` is
        // a name: a root that kept it was read, and then never changed again.
        let dir = tempfile::tempdir().expect("a temporary directory");
        std::fs::create_dir(dir.path().join("x")).expect("create");
        std::fs::write(dir.path().join("x/one.bin"), vec![b'x'; 128]).expect("write");
        let given = dir.path().join("x").join("..").join("x");

        let mut index = Index::new(scan(&given, &Progress::new()).expect("scan"), std::time::SystemTime::now());
        let changed = index.tree().root_path().join("one.bin");
        std::fs::write(&changed, vec![b'x'; 4096]).expect("write");
        std::fs::write(index.tree().root_path().join("two.bin"), vec![b'x'; 100]).expect("write");
        let observed = index.observe([changed, index.tree().root_path().join("two.bin")]);
        index.apply(observed);
        assert_eq!(index.tree().root().size.logical, 4196, "what changed under it is seen");
        #[cfg(windows)]
        assert!(!index.tree().root_path().to_string_lossy().contains(".."));
    }

    /// A fast scanner that is always available and always fails the same way.
    struct Failing(fn() -> Error);

    impl Scanner for Failing {
        fn name(&self) -> &'static str {
            "failing"
        }

        fn available(&self, _root: &Path) -> bool {
            true
        }

        fn scan(&self, _root: &Path, progress: &Progress) -> Result<Tree> {
            // Counted before failing, so a fallback that forgot to restart the
            // counters would finish above its tree.
            progress.advance(1_000, 1 << 30);
            Err((self.0)())
        }
    }

    #[test]
    fn a_fast_scanner_that_fails_gives_way_to_the_walk_and_says_why() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        std::fs::write(dir.path().join("one.bin"), vec![b'x'; 128]).expect("write");

        let progress = Progress::new();
        let tree = scan_with(&Failing(|| Error::Unavailable("the volume is busy".into())), dir.path(), &progress).expect("the walk answers");
        assert_eq!(tree.scanned_by(), "walk");
        let reason = tree.fallback().expect("the fallback is recorded");
        assert!(reason.contains("failing") && reason.contains("the volume is busy"), "{reason}");
        assert_eq!(progress.entries(), tree.root().entries - 1, "the counters restarted with the walk");
    }

    #[test]
    fn a_cancelled_fast_scan_is_not_retried_slowly() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let error = scan_with(&Failing(|| Error::Cancelled), dir.path(), &Progress::new()).expect_err("a stop is a stop");
        assert!(matches!(error, Error::Cancelled));
    }

    #[test]
    fn an_unavailable_fast_scanner_is_not_a_fallback() {
        // Not being elevated is the ordinary case, not a failure to explain.
        let dir = tempfile::tempdir().expect("a temporary directory");
        let tree = scan(dir.path(), &Progress::new()).expect("the scan succeeds");
        if !MftScanner::new().available(dir.path()) {
            assert_eq!(tree.scanned_by(), "walk");
            assert_eq!(tree.fallback(), None);
        }
    }
}
