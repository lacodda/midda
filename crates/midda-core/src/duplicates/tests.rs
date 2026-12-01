use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use super::*;
use crate::rules::RuleSet;
use crate::tree::{Kind, Node, ROOT};

/// A volume's top, where `/Windows` is Windows'.
const VOLUME: &str = if cfg!(windows) { "C:/" } else { "/" };

const MB: u64 = 1 << 20;

fn classified(tree: &Tree) -> Classified {
    let rules = RuleSet::shipped();
    crate::consumers::classify(rules, tree, &rules.survey(tree))
}

/// A file of `bytes` under `parent`, with one name unless `node` says
/// otherwise.
fn file(tree: &mut Tree, parent: NodeId, name: &str, bytes: u64, change: impl FnOnce(&mut Node)) -> NodeId {
    let mut node = Node {
        size: Size::flat(bytes),
        links: Some(1),
        ..Node::new(name.into(), parent, Kind::File)
    };
    change(&mut node);
    tree.push(parent, node)
}

fn names(set: &[Candidate]) -> Vec<String> {
    set.iter()
        .map(|file| file.path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default())
        .collect()
}

#[test]
fn the_candidates_are_the_readers_own_files_of_one_length_from_a_megabyte_up() {
    let mut tree = Tree::new(PathBuf::from(VOLUME), Some(4096));
    let work = tree.push(ROOT, Node::new("work".into(), ROOT, Kind::Directory));
    file(&mut tree, work, "a.bin", 2 * MB, |_| {});
    file(&mut tree, work, "b.bin", 2 * MB, |_| {});
    file(&mut tree, work, "small-1.bin", 1000, |_| {});
    file(&mut tree, work, "small-2.bin", 1000, |_| {});
    // Downloaded by reading it.
    file(&mut tree, work, "cloud.bin", 2 * MB, |node| node.traits = Traits::PLACEHOLDER);
    // The same file as one counted elsewhere.
    file(&mut tree, work, "second.bin", 2 * MB, |node| {
        node.traits = Traits::LINKED;
        node.links = Some(2);
    });
    // Its names could not be counted.
    file(&mut tree, work, "unknown.bin", 2 * MB, |node| node.links = None);
    file(&mut tree, work, "alone.bin", 3 * MB, |_| {});
    let windows = tree.push(ROOT, Node::new("Windows".into(), ROOT, Kind::Directory));
    file(&mut tree, windows, "system.bin", 2 * MB, |_| {});
    tree.roll_up();

    let sets = candidates(&tree, &classified(&tree));
    assert_eq!(sets.len(), 1, "{sets:?}");
    assert_eq!(names(&sets[0]), ["a.bin", "b.bin"], "Windows' file of the same length is not the reader's");
}

#[test]
fn the_file_kept_has_the_most_names_then_is_the_oldest() {
    let mut tree = Tree::new(PathBuf::from(VOLUME), Some(4096));
    let work = tree.push(ROOT, Node::new("work".into(), ROOT, Kind::Directory));
    let at = |year_secs: u64| Some(SystemTime::UNIX_EPOCH + Duration::from_secs(year_secs));
    file(&mut tree, work, "a-new.bin", 2 * MB, |node| node.modified = at(1_700_000_000));
    file(&mut tree, work, "b-old.bin", 2 * MB, |node| node.modified = at(1_300_000_000));
    file(&mut tree, work, "c-undated.bin", 2 * MB, |_| {});
    file(&mut tree, work, "d-shared.bin", 2 * MB, |node| {
        node.modified = at(1_750_000_000);
        node.links = Some(3);
        node.traits = Traits::LINKED.with(Traits::COUNTED_HERE);
    });
    tree.roll_up();

    let sets = candidates(&tree, &classified(&tree));
    assert_eq!(names(&sets[0]), ["d-shared.bin", "b-old.bin", "a-new.bin", "c-undated.bin"]);
}

/// Bytes that do not compress and do not repeat, the same for the same seed.
fn noise(length: u64, seed: u64) -> Vec<u8> {
    let mut state = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
    (0..length)
        .map(|_| {
            state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (state >> 56) as u8
        })
        .collect()
}

fn write(path: &Path, bytes: &[u8]) {
    std::fs::write(path, bytes).expect("write");
}

/// A file on the volume, as [`candidates`] would hand it on.
fn candidate(id: NodeId, path: &Path) -> Candidate {
    let metadata = std::fs::metadata(path).expect("metadata");
    Candidate {
        id,
        path: path.to_path_buf(),
        size: Size::flat(metadata.len()),
        modified: metadata.modified().ok(),
        links: 1,
    }
}

#[test]
fn copies_are_told_apart_by_every_byte_not_by_their_length_or_first_block() {
    let dir = tempfile::tempdir().expect("tempdir");
    let length = 2 * MB + 17;
    let bytes = noise(length, 1);
    let mut first_differs = bytes.clone();
    first_differs[0] ^= 1;
    let mut last_differs = bytes.clone();
    last_differs[usize::try_from(length).expect("small") - 1] ^= 1;
    let paths: Vec<PathBuf> = ["a.bin", "b.bin", "first.bin", "last.bin"].iter().map(|name| dir.path().join(name)).collect();
    write(&paths[0], &bytes);
    write(&paths[1], &bytes);
    write(&paths[2], &first_differs);
    write(&paths[3], &last_differs);
    let set = || -> Vec<Candidate> { paths.iter().zip(0..).map(|(path, id)| candidate(id, path)).collect() };

    let mut hashes = Hashes::default();
    let searching = Searching::new();
    let found = find(vec![set()], &mut hashes, &searching).expect("found");
    assert_eq!(found.copies.len(), 1, "{found:?}");
    assert_eq!(
        names(&found.copies[0].files),
        ["a.bin", "b.bin"],
        "a file differing in its last byte only is not a copy"
    );
    assert_eq!(found.copies[0].frees(), Size::flat(length));
    assert_eq!(
        searching.files(),
        4 + 3,
        "four first blocks, then three files whole: the one differing first is read no further"
    );
    assert_eq!(searching.bytes(), 4 * HEAD + 3 * length);
    assert_eq!(searching.of(), searching.bytes());

    // Asked again, nothing is read: the files are as they were.
    let again = Searching::new();
    assert_eq!(find(vec![set()], &mut hashes, &again).expect("found"), found);
    assert_eq!(again.files(), 0);

    // A file written since is read again, and only it.
    let later = SystemTime::now() + Duration::from_secs(10);
    std::fs::File::options()
        .write(true)
        .open(&paths[1])
        .expect("open")
        .set_modified(later)
        .expect("touched");
    let once_more = Searching::new();
    let found = find(vec![set()], &mut hashes, &once_more).expect("found");
    assert_eq!(names(&found.copies[0].files), ["a.bin", "b.bin"]);
    assert_eq!(once_more.files(), 2, "its first block and its whole");

    // What is not among the candidates any more is let go.
    let _ = find(Vec::new(), &mut hashes, &Searching::new()).expect("found");
    assert!(hashes.is_empty());
}

#[test]
fn a_file_that_cannot_be_read_is_said_and_compared_with_nothing() {
    let dir = tempfile::tempdir().expect("tempdir");
    let bytes = noise(MB, 2);
    let a = dir.path().join("a.bin");
    write(&a, &bytes);
    let mut missing = candidate(1, &a);
    missing.path = dir.path().join("gone.bin");
    let found = find(vec![vec![candidate(0, &a), missing]], &mut Hashes::default(), &Searching::new()).expect("found");
    assert!(found.copies.is_empty());
    assert_eq!(found.unread.len(), 1);
    assert!(found.unread[0].path.ends_with("gone.bin"));
}

#[test]
fn a_search_asked_to_stop_stops_before_it_reads() {
    let dir = tempfile::tempdir().expect("tempdir");
    let bytes = noise(MB, 3);
    let a = dir.path().join("a.bin");
    let b = dir.path().join("b.bin");
    write(&a, &bytes);
    write(&b, &bytes);
    let searching = Searching::new();
    searching.cancel();
    let mut hashes = Hashes::default();
    let stopped = find(vec![vec![candidate(0, &a), candidate(1, &b)]], &mut hashes, &searching);
    assert!(matches!(stopped, Err(crate::Error::Cancelled)));
}

fn listing(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder)
        .expect("listed")
        .map(|entry| entry.expect("entry").file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn a_copy_becomes_a_name_of_the_file_kept_and_its_path_stays() {
    let dir = tempfile::tempdir().expect("tempdir");
    if let Some(refusal) = refused_on(dir.path()) {
        eprintln!("skipped: {refusal}");
        return;
    }
    let bytes = noise(2 * MB, 4);
    let kept = dir.path().join("kept.bin");
    let copy = dir.path().join("copy.bin");
    write(&kept, &bytes);
    write(&copy, &bytes);
    let took = platform::named(&copy).and_then(|named| named.allocated).expect("measured");

    let progress = Progress::new();
    let freed = link(&kept, &copy, &progress).expect("linked");
    assert_eq!(freed, took, "what the copy took");
    assert_eq!(progress.bytes(), 2 * MB, "compared whole");

    let (ours, theirs) = (platform::named(&kept).expect("kept"), platform::named(&copy).expect("copy"));
    assert_eq!(ours.identity, theirs.identity, "one file");
    assert_eq!((ours.links, theirs.links), (Some(2), Some(2)));
    assert_eq!(std::fs::read(&copy).expect("read"), bytes, "the path reads as it did");
    assert_eq!(listing(dir.path()), ["copy.bin", "kept.bin"], "nothing left beside it");

    assert_eq!(link(&kept, &copy, &Progress::new()), Err(Unlinked::OneFile));
}

#[test]
fn a_copy_that_is_not_the_same_any_more_is_left_as_it_was() {
    let dir = tempfile::tempdir().expect("tempdir");
    let bytes = noise(2 * MB, 5);
    let mut changed = bytes.clone();
    changed[usize::try_from(2 * MB).expect("small") - 1] ^= 1;
    let kept = dir.path().join("kept.bin");
    let copy = dir.path().join("copy.bin");
    write(&kept, &bytes);
    write(&copy, &changed);

    assert_eq!(link(&kept, &copy, &Progress::new()), Err(Unlinked::Changed));
    assert_eq!(std::fs::read(&copy).expect("read"), changed);
    assert_ne!(
        platform::named(&kept).and_then(|named| named.identity),
        platform::named(&copy).and_then(|named| named.identity)
    );
    assert_eq!(listing(dir.path()), ["copy.bin", "kept.bin"]);

    // Nor one of another length, nor one that is gone.
    write(&copy, &bytes[..1000]);
    assert_eq!(link(&kept, &copy, &Progress::new()), Err(Unlinked::Changed));
    let gone = dir.path().join("gone.bin");
    assert_eq!(link(&kept, &gone, &Progress::new()), Err(Unlinked::Gone(gone)));
}

#[test]
fn nothing_is_linked_after_a_stop() {
    let dir = tempfile::tempdir().expect("tempdir");
    let bytes = noise(MB, 6);
    let kept = dir.path().join("kept.bin");
    let copy = dir.path().join("copy.bin");
    write(&kept, &bytes);
    write(&copy, &bytes);
    let progress = Progress::new();
    progress.cancel();
    assert_eq!(link(&kept, &copy, &progress), Err(Unlinked::Stopped));
    assert_ne!(
        platform::named(&kept).and_then(|named| named.identity),
        platform::named(&copy).and_then(|named| named.identity)
    );
}

#[test]
#[cfg(windows)]
fn a_read_only_copy_is_linked_and_one_held_open_is_left_as_it_was() {
    use std::os::windows::fs::OpenOptionsExt as _;

    let dir = tempfile::tempdir().expect("tempdir");
    if let Some(refusal) = refused_on(dir.path()) {
        eprintln!("skipped: {refusal}");
        return;
    }
    let bytes = noise(MB, 7);
    let kept = dir.path().join("kept.bin");
    let copy = dir.path().join("copy.bin");
    let held = dir.path().join("held.bin");
    for path in [&kept, &copy, &held] {
        write(path, &bytes);
    }
    let mut permissions = std::fs::metadata(&copy).expect("metadata").permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(&copy, permissions).expect("read-only");
    assert!(link(&kept, &copy, &Progress::new()).is_ok());
    assert_eq!(std::fs::read(&copy).expect("read"), bytes);

    // Open with no sharing at all, as a program that owns a file opens it.
    let open = std::fs::File::options().read(true).share_mode(0).open(&held).expect("held open");
    assert_eq!(link(&kept, &held, &Progress::new()), Err(Unlinked::Busy));
    drop(open);
    assert_eq!(std::fs::read(&held).expect("read"), bytes);
    assert_eq!(listing(dir.path()), ["copy.bin", "held.bin", "kept.bin"], "nothing left beside them");
}

#[test]
#[cfg(windows)]
fn ntfs_says_nothing_against_linking() {
    let dir = tempfile::tempdir().expect("tempdir");
    if crate::mft::volume::describe(dir.path()).is_some_and(|(filesystem, _)| filesystem == "NTFS") {
        assert_eq!(refused_on(dir.path()), None);
    }
}
