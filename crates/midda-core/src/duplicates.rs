//! Copies of the same bytes, and making each set of them one file.
//!
//! A photo library copied to a second folder "to be safe", an archive
//! downloaded twice, the same dataset in three working copies: each copy
//! takes its own space, and the disk analyzer that says "this folder is
//! large" says nothing of the fact that half of it is somewhere else too.
//! This module finds them, and turns a copy into a second name of the file
//! kept: the path stays, the program that opens it opens the same bytes, and
//! the space the copy took comes back. See
//! `docs/adr/0021-copies-become-one-file.md`.
//!
//! # Which files
//!
//! Files of one megabyte or more ([`SMALLEST`]): below it a copy costs less
//! than reading it to find out, and a volume has millions of them. Only the
//! reader's own - documents, media, development, what midda does not
//! recognise ([`OWN`]), the same reader's folders a working copy is looked
//! for in (ADR 0020). What a program keeps is the program's: two programs
//! that ship the same library, linked, are one file that either updater
//! writes through. Nothing a rule claims whole is looked into - a copy
//! inside a `node_modules` goes with the `node_modules`. A file in the cloud
//! is never read: reading it would download it. A second name of a file is
//! not a copy of it; the file is counted once, as everywhere else (ADR 0005).
//!
//! # How they are found
//!
//! By length first: files of different lengths are not copies, and most
//! lengths on a volume are held by one file. Then by a hash of the first
//! [`HEAD`] bytes, which tells most files of one length apart for the price
//! of one read each; then by a hash of the whole. The hash is BLAKE3: two
//! different files do not share one. What was read is kept by path, length
//! and write time ([`Hashes`]), so a tree that changed is searched again by
//! reading only what changed.
//!
//! # Which one is kept
//!
//! Any of them could be: the bytes are the same. The file that already has
//! the most names first - it is shared already, and linking the rest to it
//! changes nothing about it - then the oldest, then the first a scan reaches
//! ([`Tree::scan_order`]). The reader can keep another.
//!
//! # Linking
//!
//! [`link`] checks the copy against the kept file byte for byte, with both
//! held so that nothing writes to them meanwhile, then makes a second name of
//! the kept file beside the copy and renames it over the copy: there is no
//! moment at which the copy's path is missing. Afterwards the two names are
//! one file. That is the price, said everywhere it is offered: what a program
//! writes through one name is in the other, and the copy's own dates and
//! attributes are the kept file's from then on.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering as Atomic};
use std::time::SystemTime;

use crate::consumers::{Classified, Consumer};
use crate::platform;
use crate::scanner::Progress;
use crate::size::{Size, SizeBasis};
use crate::traits::Traits;
use crate::tree::{NodeId, Tree};

/// The shortest file looked at: one megabyte.
///
/// A copy of a smaller one gives back less than it costs to read the file
/// and its neighbours of the same length to find out, and a system volume
/// holds millions of them. Not a setting: a reader who wants smaller copies
/// found wants a different tool, not a different number.
pub const SMALLEST: u64 = 1 << 20;

/// How much of a file is read first: enough to tell apart most files of one
/// length - a photo, a video, an archive differ in their first block - for
/// one small read each.
pub const HEAD: u64 = 64 * 1024;

/// How much is read at a time, and how often a stop is listened for.
const CHUNK: usize = 1 << 20;

/// Whose files are looked at: the reader's own, as the rules' `within` says
/// it for working copies (ADR 0020). What Windows, a program, a game, a
/// browser or a virtual disk keeps is theirs, and linked it would be written
/// through by whatever writes the other name.
pub const OWN: [Consumer; 4] = [Consumer::Documents, Consumer::Media, Consumer::Development, Consumer::Unrecognised];

/// A BLAKE3 hash.
pub type Digest = [u8; 32];

/// A file that may be a copy of another, as the tree has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub id: NodeId,
    pub path: PathBuf,
    pub size: Size,
    pub modified: Option<SystemTime>,
    /// How many names the file has on the volume. One that has more is kept,
    /// never linked: replacing one of its names would leave its bytes under
    /// the others, and give nothing back.
    pub links: u32,
}

/// Every set of files that are the same length and may be copies of each
/// other: two or more distinct files the reader owns, at least [`SMALLEST`]
/// long, none of them in the cloud. Each set is in the order of which to keep
/// ([`Candidate`]s are listed as [`Copies`] will list them), the longest
/// files first.
///
/// Reads nothing but the tree: what the files hold is [`find`]'s to read.
#[must_use]
pub fn candidates(tree: &Tree, classified: &Classified) -> Vec<Vec<Candidate>> {
    let mut by_length: HashMap<u64, Vec<NodeId>> = HashMap::new();
    for (id, node) in tree.nodes() {
        if node.is_directory() || node.size.logical < SMALLEST {
            continue;
        }
        // A second name is the same file, counted under its first; a file in
        // the cloud is downloaded by reading it.
        if node.traits.is_shared_name() || node.traits.has(Traits::PLACEHOLDER) {
            continue;
        }
        // A file whose names could not be counted - a link, a file that would
        // not open - is not one to replace: unknown is not one name.
        if node.links.is_none() {
            continue;
        }
        if !classified.of(id).is_some_and(|whose| OWN.contains(&whose)) {
            continue;
        }
        by_length.entry(node.size.logical).or_default().push(id);
    }
    let mut sets: Vec<Vec<Candidate>> = by_length
        .into_values()
        .filter(|ids| ids.len() > 1)
        .map(|ids| {
            let mut set: Vec<Candidate> = ids
                .into_iter()
                .map(|id| {
                    let node = tree.node(id);
                    Candidate {
                        id,
                        path: tree.path_of(id),
                        size: node.size,
                        modified: node.modified,
                        links: node.links.unwrap_or(1),
                    }
                })
                .collect();
            set.sort_by(|a, b| kept_first(tree, a, b));
            set
        })
        .collect();
    sets.sort_by(|a, b| b[0].size.logical.cmp(&a[0].size.logical).then_with(|| tree.scan_order(a[0].id, b[0].id)));
    sets
}

/// The order a set is listed in, the file kept by default first: the most
/// names, then the oldest, then the first a scan reaches.
fn kept_first(tree: &Tree, a: &Candidate, b: &Candidate) -> Ordering {
    b.links
        .cmp(&a.links)
        .then_with(|| match (a.modified, b.modified) {
            (Some(a), Some(b)) => a.cmp(&b),
            // A time the volume did not give is not old.
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => Ordering::Equal,
        })
        .then_with(|| tree.scan_order(a.id, b.id))
}

/// What was read of files, by path: kept between searches, and read again
/// only of a file whose length or write time is not what it was.
#[derive(Debug, Default)]
pub struct Hashes {
    by_path: HashMap<PathBuf, Hashed>,
}

/// What was read of one file, and the file it was read of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Hashed {
    length: u64,
    modified: SystemTime,
    head: Option<Digest>,
    whole: Option<Digest>,
}

impl Hashes {
    /// How many files something is known of.
    #[must_use]
    pub fn len(&self) -> usize {
        self.by_path.len()
    }

    /// Whether nothing is known of any file.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.by_path.is_empty()
    }

    /// What is known of `file`, when it is still the file it was read as.
    fn of(&self, file: &Candidate) -> Option<Hashed> {
        let modified = file.modified?;
        self.by_path
            .get(&file.path)
            .copied()
            .filter(|hashed| hashed.length == file.size.logical && hashed.modified == modified)
    }

    /// Keeps what was read of `file`. A file the volume gave no write time
    /// is not kept: nothing would say when it changed.
    fn keep(&mut self, file: &Candidate, head: Option<Digest>, whole: Option<Digest>) {
        let Some(modified) = file.modified else {
            return;
        };
        let length = file.size.logical;
        let held = self.by_path.entry(file.path.clone()).or_insert(Hashed {
            length,
            modified,
            head: None,
            whole: None,
        });
        if held.length != length || held.modified != modified {
            *held = Hashed {
                length,
                modified,
                head: None,
                whole: None,
            };
        }
        held.head = head.or(held.head);
        held.whole = whole.or(held.whole);
    }
}

/// How far a search is, and the word to stop it.
#[derive(Debug, Default)]
pub struct Searching {
    files: AtomicU64,
    bytes: AtomicU64,
    of: AtomicU64,
    cancelled: AtomicBool,
}

impl Searching {
    /// A search not begun.
    #[must_use]
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// How many files have been read, whole or their first block.
    #[must_use]
    pub fn files(&self) -> u64 {
        self.files.load(Atomic::Relaxed)
    }

    /// How many bytes have been read.
    #[must_use]
    pub fn bytes(&self) -> u64 {
        self.bytes.load(Atomic::Relaxed)
    }

    /// How many bytes there are to read, as far as is known: what the
    /// first blocks leave to read whole is added once they are read.
    #[must_use]
    pub fn of(&self) -> u64 {
        self.of.load(Atomic::Relaxed)
    }

    /// Asks the search to stop at the next block.
    pub fn cancel(&self) {
        self.cancelled.store(true, Atomic::Relaxed);
    }

    /// Whether it was asked to stop.
    #[must_use]
    pub fn cancelled(&self) -> bool {
        self.cancelled.load(Atomic::Relaxed)
    }
}

/// Files that hold the same bytes, the one kept by default first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Copies {
    pub digest: Digest,
    pub files: Vec<Candidate>,
}

impl Copies {
    /// What tells this set from every other: the hash, as it is written.
    #[must_use]
    pub fn key(&self) -> String {
        use std::fmt::Write as _;

        self.digest.iter().fold(String::with_capacity(64), |mut key, byte| {
            let _ = write!(key, "{byte:02x}");
            key
        })
    }

    /// What the copies take: every file but the one kept.
    #[must_use]
    pub fn holds(&self) -> Size {
        self.files.iter().skip(1).map(|file| file.size).sum()
    }

    /// What linking every copy to the file kept would give back: the
    /// copies with no other name.
    #[must_use]
    pub fn frees(&self) -> Size {
        self.files.iter().skip(1).filter(|file| file.links == 1).map(|file| file.size).sum()
    }
}

/// A file that could not be read, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unread {
    pub path: PathBuf,
    pub why: String,
}

/// What a search found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    /// Every set of copies, those whose linking gives most back first.
    pub copies: Vec<Copies>,
    /// The files that could not be read, and are compared with nothing.
    pub unread: Vec<Unread>,
}

/// What a search found, in the order it is told and added up: the same for
/// the window and the command line, whatever each says of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listing<'a> {
    /// The sets listed, those whose linking gives most back first, each with
    /// what that is.
    pub sets: Vec<(&'a Copies, Size)>,
    /// How many sets there are, and how many copies beside the files kept.
    pub count: u64,
    pub copies: u64,
    /// What the copies take, and what linking them all gives back.
    pub holds: Size,
    pub frees: Size,
    /// The sets past those listed: how many, and what they give back.
    pub more: u64,
    pub more_frees: Size,
}

impl Found {
    /// The sets of copies, `limit` of them listed, those whose linking gives
    /// most back on `basis` first. `linkable` is whether the volume links at
    /// all ([`refused_on`]): where it does not, nothing comes back by linking,
    /// and what takes most is first.
    #[must_use]
    pub fn listing(&self, basis: SizeBasis, linkable: bool, limit: usize) -> Listing<'_> {
        let frees = |copies: &Copies| if linkable { copies.frees() } else { Size::zero() };
        let mut sets: Vec<(&Copies, Size)> = self.copies.iter().map(|copies| (copies, frees(copies))).collect();
        sets.sort_by(|(a, a_frees), (b, b_frees)| {
            basis
                .of(*b_frees)
                .cmp(&basis.of(*a_frees))
                .then_with(|| basis.of(b.holds()).cmp(&basis.of(a.holds())))
                .then_with(|| a.files[0].path.cmp(&b.files[0].path))
        });
        let rest = sets.split_off(limit.min(sets.len()));
        Listing {
            count: self.copies.len() as u64,
            copies: self.copies.iter().map(|copies| copies.files.len() as u64 - 1).sum(),
            holds: self.copies.iter().map(Copies::holds).sum(),
            frees: self.copies.iter().map(frees).sum(),
            more: rest.len() as u64,
            more_frees: rest.iter().map(|&(_, frees)| frees).sum(),
            sets,
        }
    }
}

/// Why reading a file gave no hash.
enum Failed {
    Stopped,
    /// It is not the length the tree says now: the tree catches up, and the
    /// next search reads it as it is.
    Changed,
    Unreadable(String),
}

/// Reads `sets` - what [`candidates`] gave - and says which files in them
/// hold the same bytes. What `hashes` knows is not read again, and what is
/// read is kept in it; what it knew of files no longer among the candidates
/// is let go.
///
/// # Errors
///
/// [`crate::Error::Cancelled`] when `searching` was asked to stop. What was
/// read until then is kept in `hashes`, so a search begun again reads on
/// from there.
pub fn find(sets: Vec<Vec<Candidate>>, hashes: &mut Hashes, searching: &Searching) -> crate::Result<Found> {
    let mut found = Found::default();
    let mut buffer = vec![0_u8; CHUNK];
    let looked_at: HashSet<PathBuf> = sets.iter().flatten().map(|file| file.path.clone()).collect();

    // The first blocks.
    let first: u64 = sets
        .iter()
        .flatten()
        .filter(|file| hashes.of(file).and_then(|hashed| hashed.head).is_none())
        .map(|file| file.size.logical.min(HEAD))
        .sum();
    searching.of.fetch_add(first, Atomic::Relaxed);
    let mut alike: Vec<Vec<Candidate>> = Vec::new();
    for set in sets {
        let mut heads: Vec<(Digest, Vec<Candidate>)> = Vec::new();
        for file in set {
            let head = match hashes.of(&file).and_then(|hashed| hashed.head) {
                Some(head) => head,
                None => match digest(&file, HEAD, searching, &mut buffer) {
                    Ok(head) => {
                        hashes.keep(&file, Some(head), (file.size.logical <= HEAD).then_some(head));
                        head
                    }
                    Err(Failed::Stopped) => return Err(crate::Error::Cancelled),
                    Err(Failed::Changed) => continue,
                    Err(Failed::Unreadable(why)) => {
                        found.unread.push(Unread { path: file.path, why });
                        continue;
                    }
                },
            };
            match heads.iter_mut().find(|(digest, _)| *digest == head) {
                Some((_, files)) => files.push(file),
                None => heads.push((head, vec![file])),
            }
        }
        alike.extend(heads.into_iter().map(|(_, files)| files).filter(|files| files.len() > 1));
    }

    // The whole of what the first blocks did not tell apart.
    let whole: u64 = alike
        .iter()
        .flatten()
        .filter(|file| hashes.of(file).and_then(|hashed| hashed.whole).is_none())
        .map(|file| file.size.logical)
        .sum();
    searching.of.fetch_add(whole, Atomic::Relaxed);
    for set in alike {
        let mut wholes: Vec<(Digest, Vec<Candidate>)> = Vec::new();
        for file in set {
            let digest = match hashes.of(&file).and_then(|hashed| hashed.whole) {
                Some(whole) => whole,
                None => match digest(&file, u64::MAX, searching, &mut buffer) {
                    Ok(whole) => {
                        hashes.keep(&file, None, Some(whole));
                        whole
                    }
                    Err(Failed::Stopped) => return Err(crate::Error::Cancelled),
                    Err(Failed::Changed) => continue,
                    Err(Failed::Unreadable(why)) => {
                        found.unread.push(Unread { path: file.path, why });
                        continue;
                    }
                },
            };
            match wholes.iter_mut().find(|(held, _)| *held == digest) {
                Some((_, files)) => files.push(file),
                None => wholes.push((digest, vec![file])),
            }
        }
        found.copies.extend(
            wholes
                .into_iter()
                .filter(|(_, files)| files.len() > 1)
                .map(|(digest, files)| Copies { digest, files }),
        );
    }
    found.copies.sort_by(|a, b| {
        b.frees()
            .allocated
            .cmp(&a.frees().allocated)
            .then_with(|| b.holds().allocated.cmp(&a.holds().allocated))
    });
    hashes.by_path.retain(|path, _| looked_at.contains(path));
    Ok(found)
}

/// The BLAKE3 hash of the first `upto` bytes of `file` - all of it when it
/// is shorter.
fn digest(file: &Candidate, upto: u64, searching: &Searching, buffer: &mut [u8]) -> Result<Digest, Failed> {
    // Asked of the entry before it is opened: a file put in the cloud since
    // the tree was read is not to be downloaded by reading it.
    let metadata = std::fs::symlink_metadata(&file.path).map_err(|error| Failed::Unreadable(error.to_string()))?;
    if !metadata.is_file() || platform::traits_of(&metadata).has(Traits::PLACEHOLDER) {
        return Err(Failed::Changed);
    }
    let _kept = platform::keeping_access_time(&file.path);
    let mut opened = std::fs::File::open(&file.path).map_err(|error| Failed::Unreadable(error.to_string()))?;
    let length = opened.metadata().map_err(|error| Failed::Unreadable(error.to_string()))?.len();
    if length != file.size.logical {
        return Err(Failed::Changed);
    }
    let mut hasher = blake3::Hasher::new();
    let mut left = upto.min(length);
    while left > 0 {
        if searching.cancelled() {
            return Err(Failed::Stopped);
        }
        let want = usize::try_from(left).map_or(buffer.len(), |left| left.min(buffer.len()));
        let read = opened.read(&mut buffer[..want]).map_err(|error| Failed::Unreadable(error.to_string()))?;
        if read == 0 {
            // Shorter than it said it was: it is being written.
            return Err(Failed::Changed);
        }
        hasher.update(&buffer[..read]);
        left -= read as u64;
        searching.bytes.fetch_add(read as u64, Atomic::Relaxed);
    }
    searching.files.fetch_add(1, Atomic::Relaxed);
    Ok(*hasher.finalize().as_bytes())
}

/// Why the volume `path` is on cannot give a file a second name, when it
/// cannot: FAT and exFAT have one name per file; NTFS and ReFS link.
#[must_use]
pub fn refused_on(path: &Path) -> Option<String> {
    imp::refused_on(path)
}

/// Why a copy was not linked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unlinked {
    /// The reader stopped before this one.
    Stopped,
    /// It is a name of the kept file already.
    OneFile,
    /// It does not hold the kept file's bytes now: one of the two changed
    /// since they were read.
    Changed,
    /// The file at this path is not a plain file now.
    Gone(PathBuf),
    /// It is on another volume than the kept file.
    OtherVolume,
    /// Another program has it, or the kept file, open.
    Busy,
    /// The kept file has as many names as the volume allows.
    TooManyNames,
    /// The volume refused, in its own words.
    Refused(String),
}

impl Unlinked {
    /// The reason, as a sentence's ending: "not linked: …".
    #[must_use]
    pub fn say(&self) -> String {
        match self {
            Self::Stopped => "stopped before it".to_owned(),
            Self::OneFile => "it is a name of the kept file already".to_owned(),
            Self::Changed => "it is not the same as the kept file any more: one of them changed since they were read".to_owned(),
            Self::Gone(path) => format!("{} is not a plain file there now", path.display()),
            Self::OtherVolume => "it is on another volume than the kept file, and a file's names are all on one volume".to_owned(),
            Self::Busy => "it or the kept file is open in another program".to_owned(),
            Self::TooManyNames => "the kept file has as many names as the volume allows".to_owned(),
            Self::Refused(why) => why.clone(),
        }
    }
}

impl std::fmt::Display for Unlinked {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.say())
    }
}

/// Makes `copy` a second name of the file at `kept`, once it is checked to
/// hold the same bytes, and returns what came back on disk: what the copy
/// took, when it had no other name.
///
/// The two are compared byte for byte, each held so that nothing writes to
/// it while they are. Then a second name of the kept file is made beside the
/// copy and renamed over it: the copy's path is never missing, and a failure
/// at any step leaves the copy as it was. `progress` counts the bytes
/// compared, and a stop is listened for between blocks.
///
/// # Errors
///
/// Why it was not linked: see [`Unlinked`].
pub fn link(kept: &Path, copy: &Path, progress: &Progress) -> Result<u64, Unlinked> {
    if progress.cancelled() {
        return Err(Unlinked::Stopped);
    }
    let length = plain_length(kept)?;
    if plain_length(copy)? != length {
        return Err(Unlinked::Changed);
    }
    let kept_named = platform::named(kept).ok_or_else(|| Unlinked::Gone(kept.to_path_buf()))?;
    let copy_named = platform::named(copy).ok_or_else(|| Unlinked::Gone(copy.to_path_buf()))?;
    if let (Some(ours), Some(theirs)) = (kept_named.identity, copy_named.identity) {
        if ours == theirs {
            return Err(Unlinked::OneFile);
        }
        if ours.volume != theirs.volume {
            return Err(Unlinked::OtherVolume);
        }
    }
    same_bytes(kept, copy, length, progress)?;
    // What the copy took comes back only when this was its one name.
    let freed = if copy_named.links == Some(1) {
        copy_named.allocated.unwrap_or(length)
    } else {
        0
    };

    let beside = beside(kept, copy)?;
    // A read-only file is not renamed over; the name that replaces it has
    // the kept file's attributes, whatever the copy's were.
    let read_only = imp::writable(copy);
    if let Err(error) = std::fs::rename(&beside, copy) {
        let _ = std::fs::remove_file(&beside);
        if read_only {
            imp::read_only(copy);
        }
        return Err(unlinked(&error));
    }
    match platform::named(copy).and_then(|named| named.identity) {
        Some(now) if kept_named.identity.is_some_and(|file| file != now) => {
            Err(Unlinked::Refused("the copy is not a name of the kept file afterwards".to_owned()))
        }
        _ => Ok(freed),
    }
}

/// The length of the plain file at `path`: not a folder, and not a link to
/// something else.
fn plain_length(path: &Path) -> Result<u64, Unlinked> {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_file() => Ok(metadata.len()),
        _ => Err(Unlinked::Gone(path.to_path_buf())),
    }
}

/// Whether the two files hold the same `length` bytes, read with both held
/// so that nothing writes to either meanwhile, and nothing past the length.
fn same_bytes(kept: &Path, copy: &Path, length: u64, progress: &Progress) -> Result<(), Unlinked> {
    let _kept_time = platform::keeping_access_time(kept);
    let _copy_time = platform::keeping_access_time(copy);
    let mut ours = imp::open_still(kept).map_err(|error| unlinked(&error))?;
    let mut theirs = imp::open_still(copy).map_err(|error| unlinked(&error))?;
    let mut left = vec![0_u8; CHUNK];
    let mut right = vec![0_u8; CHUNK];
    let mut done = 0_u64;
    while done < length {
        if progress.cancelled() {
            return Err(Unlinked::Stopped);
        }
        let want = usize::try_from(length - done).map_or(CHUNK, |left| left.min(CHUNK));
        ours.read_exact(&mut left[..want]).map_err(|_| Unlinked::Changed)?;
        theirs.read_exact(&mut right[..want]).map_err(|_| Unlinked::Changed)?;
        if left[..want] != right[..want] {
            return Err(Unlinked::Changed);
        }
        done += want as u64;
        progress.advance(0, want as u64);
    }
    // A file that grew since its length was read is not the one compared.
    let mut more = [0_u8; 1];
    if ours.read(&mut more).map_err(|_| Unlinked::Changed)? != 0 || theirs.read(&mut more).map_err(|_| Unlinked::Changed)? != 0 {
        return Err(Unlinked::Changed);
    }
    Ok(())
}

/// Makes a second name of `kept` beside `copy`, under a name nothing else
/// has, and returns it.
fn beside(kept: &Path, copy: &Path) -> Result<PathBuf, Unlinked> {
    let folder = copy.parent().ok_or_else(|| Unlinked::Gone(copy.to_path_buf()))?;
    let name = copy.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    for attempt in 0..100 {
        let candidate = folder.join(format!(".{name}.midda-link-{attempt}"));
        match std::fs::hard_link(kept, &candidate) {
            Ok(()) => return Ok(candidate),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(unlinked(&error)),
        }
    }
    Err(Unlinked::Refused(format!("{} holds a hundred names midda left there", folder.display())))
}

/// What an error from the volume means for a link.
fn unlinked(error: &std::io::Error) -> Unlinked {
    use std::io::ErrorKind;

    if let Some(said) = imp::said(error) {
        return said;
    }
    match error.kind() {
        ErrorKind::CrossesDevices => Unlinked::OtherVolume,
        ErrorKind::TooManyLinks => Unlinked::TooManyNames,
        ErrorKind::Unsupported => Unlinked::Refused("this volume cannot give a file a second name".to_owned()),
        _ => Unlinked::Refused(error.to_string()),
    }
}

#[cfg(windows)]
mod imp {
    use std::os::windows::fs::OpenOptionsExt as _;
    use std::path::Path;

    use windows_sys::Win32::Foundation::{ERROR_INVALID_FUNCTION, ERROR_LOCK_VIOLATION, ERROR_NOT_SUPPORTED, ERROR_SHARING_VIOLATION};
    use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;

    /// `FILE_SUPPORTS_HARD_LINKS`: the volume gives a file several names.
    const SUPPORTS_HARD_LINKS: u32 = 0x0040_0000;

    pub(super) fn refused_on(path: &Path) -> Option<String> {
        let Some((filesystem, flags)) = crate::mft::volume::describe(path) else {
            return Some("the volume this is on could not be asked what it can do".to_owned());
        };
        (flags & SUPPORTS_HARD_LINKS == 0).then(|| format!("{filesystem} cannot give a file a second name; NTFS can"))
    }

    /// Opens `path` to read, letting others read it too and nobody write it
    /// or delete it while it is open.
    pub(super) fn open_still(path: &Path) -> std::io::Result<std::fs::File> {
        std::fs::File::options().read(true).share_mode(FILE_SHARE_READ).open(path)
    }

    /// What a Windows error means for a link, where its kind does not say:
    /// another program has the file, or the volume has no second names.
    pub(super) fn said(error: &std::io::Error) -> Option<super::Unlinked> {
        let code = u32::try_from(error.raw_os_error()?).ok()?;
        if code == ERROR_SHARING_VIOLATION || code == ERROR_LOCK_VIOLATION {
            Some(super::Unlinked::Busy)
        } else if code == ERROR_INVALID_FUNCTION || code == ERROR_NOT_SUPPORTED {
            Some(super::Unlinked::Refused("this volume cannot give a file a second name".to_owned()))
        } else {
            None
        }
    }

    /// Takes the read-only attribute off `path`, and says whether it was on.
    pub(super) fn writable(path: &Path) -> bool {
        let Ok(metadata) = std::fs::metadata(path) else {
            return false;
        };
        let mut permissions = metadata.permissions();
        if !permissions.readonly() {
            return false;
        }
        #[allow(clippy::permissions_set_readonly_false, reason = "Windows: this clears one attribute bit and nothing else")]
        permissions.set_readonly(false);
        std::fs::set_permissions(path, permissions).is_ok()
    }

    /// Puts the read-only attribute back on `path`.
    pub(super) fn read_only(path: &Path) {
        if let Ok(metadata) = std::fs::metadata(path) {
            let mut permissions = metadata.permissions();
            permissions.set_readonly(true);
            let _ = std::fs::set_permissions(path, permissions);
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use std::path::Path;

    pub(super) const fn refused_on(_path: &Path) -> Option<String> {
        None
    }

    /// Unix has no share modes to hold a file still with: it is opened to
    /// read, and the comparison is all the check there is.
    pub(super) fn open_still(path: &Path) -> std::io::Result<std::fs::File> {
        std::fs::File::open(path)
    }

    /// Unix says it all in the error's kind.
    pub(super) const fn said(_error: &std::io::Error) -> Option<super::Unlinked> {
        None
    }

    /// A read-only mode does not stop a rename over the file on Unix.
    pub(super) const fn writable(_path: &Path) -> bool {
        false
    }

    pub(super) const fn read_only(_path: &Path) {}
}

#[cfg(test)]
mod tests;
