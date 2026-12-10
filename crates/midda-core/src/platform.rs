//! Where the second number comes from.
//!
//! `std::fs::Metadata` reports the logical size on every platform and the
//! allocated size on none of them. On Windows it is `AllocationSize` from
//! `GetFileInformationByHandleEx(FileStandardInfo)`.
//!
//! `GetCompressedFileSizeW` is the obvious-looking candidate and it is the
//! wrong one. Measured on an NTFS volume with 4 KiB clusters:
//!
//! | file | logical | `AllocationSize` | `GetCompressedFileSizeW` |
//! | --- | --- | --- | --- |
//! | 5000 bytes, plain | 5000 | 8192 | 5000 |
//! | 100 bytes, resident | 100 | 104 | 100 |
//! | 360 KB, NTFS-compressed | 360000 | 45056 | 45056 |
//!
//! The two agree only when a file is compressed or sparse. For an ordinary
//! file — which is nearly every file on a disk — `GetCompressedFileSizeW`
//! hands back the logical size unrounded, so a scanner built on it would report
//! the number it was written to replace and no test on a compressed fixture
//! would notice.
//!
//! Note the resident case: a 100-byte file occupies 104 bytes, not a cluster,
//! because NTFS stores small files inside the MFT record itself. Rounding every
//! small file up to a cluster would overstate a directory of many tiny files by
//! forty times. This is measured, not assumed — see the tests below.
//!
//! Everywhere else — which for midda means Linux in CI, keeping the walk
//! honest per ADR 0001 — `st_blocks` is the real answer and is used directly.

use std::fs::Metadata;
use std::path::Path;
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};

use crate::size::{Size, round_up_to_cluster};
use crate::traits::Traits;

/// The cluster size to assume when the volume will not say.
///
/// 4 KiB is the NTFS default for every volume size up to 16 TB and the ext4
/// default too, so an assumed answer is the right answer on almost every
/// machine this runs on.
pub const ASSUMED_CLUSTER_BYTES: u64 = 4096;

/// Everything one file had to be opened to learn.
///
/// Gathered in one call because the expensive part is the handle, not the
/// questions asked through it: the size, the link count and the file identity
/// all come out of the same open file, and asking them separately would open a
/// system volume's worth of files three times over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Measured {
    /// What the file takes, both ways.
    pub size: Size,
    /// Why the two numbers differ, when they do.
    pub traits: Traits,
    /// How many names this file has on the volume, when the platform says.
    ///
    /// `1` for nearly every file. Greater than one means the bytes are reachable
    /// under another name too, and counting them once per name is the mistake
    /// [`crate::links`] exists to undo. `None` when it could not be asked, which
    /// is kept distinct from `Some(1)`: the second is a measurement, the first
    /// is a gap.
    pub links: Option<u32>,
    /// What identifies these bytes on this volume, when the platform says.
    ///
    /// Two entries with the same identity are the same file under two names.
    /// `None` when it could not be asked — and an unknown identity is never
    /// equal to another unknown one, which is why this is an `Option` rather
    /// than a zero.
    pub identity: Option<FileIdentity>,
    /// When the file was last written, as the file itself says.
    pub modified: Option<SystemTime>,
    /// When the file was last opened for its contents, as the file itself
    /// says - whether or not the volume keeps that up to date, which is the
    /// caller's to ask ([`access_times_kept`]).
    pub accessed: Option<SystemTime>,
}

/// What makes a file the same file, whatever it is called.
///
/// On Windows this is the volume serial plus the 128-bit file id. The volume
/// part is not ceremony: a scan can cross a mount point, and two files on
/// different volumes may share a file id without sharing a byte. On Unix it is
/// the device and inode, which is the same idea with shorter numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileIdentity {
    /// Which volume the bytes are on.
    pub volume: u64,
    /// Which file on that volume.
    pub file: u128,
}

/// Measures a file both ways, and learns why.
///
/// `metadata` has already been read by the caller — a walk gets it from the
/// directory entry, which on Windows costs nothing extra — so only what needs
/// an open handle is asked for here.
#[must_use]
pub fn measure(path: &Path, metadata: &Metadata, cluster_bytes: u64) -> Measured {
    let logical = metadata.len();
    let traits = traits_of(metadata);

    let Some(opened) = imp::interrogate(path) else {
        // No handle: the size falls back to the cluster rounding, and the two
        // facts that need one are reported as unknown rather than as "one name,
        // no identity", which would read as a measurement.
        return Measured {
            size: Size {
                logical,
                allocated: round_up_to_cluster(logical, cluster_bytes),
            },
            traits,
            links: None,
            identity: None,
            modified: metadata.modified().ok(),
            accessed: metadata.accessed().ok().filter(|&time| time != unset_filetime()),
        };
    };

    // The handle's length over the directory entry's. On NTFS a file with
    // several names keeps a copy of its size in each directory that names it,
    // and only the copy under the name that was written through is brought up
    // to date: the other names go on reporting the old length until something
    // opens them. The handle answers from the file itself.
    let logical = opened.logical.unwrap_or(logical);
    let size = Size {
        logical,
        allocated: opened.allocated.unwrap_or_else(|| round_up_to_cluster(logical, cluster_bytes)),
    };
    Measured {
        size,
        traits: traits.with(overlay_of(path, size, traits)),
        links: opened.links,
        identity: opened.identity,
        // Like the length, the write time is the file's own rather than the
        // copy in the directory entry: that copy lags under every name but the
        // one written through, and for a directory it lags its own contents.
        // Measured in CI, 2026-09-23: a directory's entry two milliseconds
        // behind the directory.
        modified: opened.modified.or_else(|| metadata.modified().ok()),
        accessed: opened.accessed,
    }
}

/// What the Windows Overlay Filter adds to a file's traits: `COMPRESSED`
/// when it keeps the file compressed, nothing otherwise.
///
/// `compact /exe` and a CompactOS system volume store a file's bytes
/// compressed in a stream of their own, and the filter hides every bit that
/// would say so: the file reads as plain and occupies a fraction of its
/// size, which without a word is a number that looks wrong. The filter is
/// asked only of a file that occupies less than it reads and that nothing
/// else explains: asked of every file, it is a second call per file across a
/// system volume to learn nothing - and a file the filter keeps always
/// occupies less, since the filter refuses to compress what saves no cluster
/// (`ERROR_COMPRESSION_NOT_BENEFICIAL`). The MFT reader says the same of the
/// same files by the same test ([`crate::mft::Record::traits`]).
fn overlay_of(path: &Path, size: Size, traits: Traits) -> Traits {
    let explained = traits.has(Traits::COMPRESSED) || traits.has(Traits::SPARSE) || traits.has(Traits::PLACEHOLDER);
    if size.allocated < size.logical && !explained && imp::overlaid(path) {
        Traits::COMPRESSED
    } else {
        Traits::none()
    }
}

/// Whether the Windows Overlay Filter keeps the file at `path`: `compact
/// /exe`, CompactOS. Asked by the compression, which is Windows' alone.
#[cfg(windows)]
pub(crate) fn overlaid(path: &Path) -> bool {
    imp::overlaid(path)
}

/// A setting of Windows' filesystems, under
/// `HKLM\SYSTEM\CurrentControlSet\Control\FileSystem`, when it is there.
#[cfg(windows)]
pub(crate) fn filesystem_setting(name: &str) -> Option<u32> {
    imp::setting(name)
}

/// The time a `FILETIME` of zero reads as: 1601-01-01, which a volume
/// reports for a time it does not keep. Never a time a file was opened.
fn unset_filetime() -> SystemTime {
    filetime_to_system_time(0).unwrap_or(SystemTime::UNIX_EPOCH)
}

/// Whether the volume `path` is on keeps the time each file was last opened
/// up to date.
///
/// Windows can stop doing so, and on most machines it has: NTFS keeps the
/// last access time only while `NtfsDisableLastAccessUpdate` says so - since
/// Windows 10 1803 the system decides, and decides "no" for a system volume
/// larger than 128 GB - and ReFS only while `RefsDisableLastAccessUpdate` is
/// zero, which by default it is not. A volume that does not keep it still
/// answers the question, with the moment the file was made or whatever an
/// installer set, and an answer that looks like "opened in 2019" and means
/// nothing is worse than none. So a time a file was opened is read only where
/// this says yes; everywhere else, and wherever the setting cannot be read,
/// there is none. FAT and exFAT keep a date at most, and are not asked.
#[must_use]
pub fn access_times_kept(path: &Path) -> bool {
    imp::access_times_kept(path)
}

/// Keeps the time the file at `path` was last opened as it is now, while
/// midda reads it.
///
/// midda reads a few files for what they say - a shortcut's target, an
/// installer's product, a virtual disk's contents - and a read is an
/// opening, which on a volume that keeps access times makes the file look
/// opened today. Every launch would then report every shortcut and installer
/// as just used. The guard reads the time first and puts it back when it is
/// dropped. Where the file cannot be opened to write its times - another
/// account's file, a read-only share - it does nothing, and the read may
/// move the time as any other program's would.
#[must_use]
pub fn keeping_access_time(path: &Path) -> AccessKept {
    AccessKept(imp::hold_access_time(path))
}

/// A file's last access time, held to be put back. See
/// [`keeping_access_time`].
pub struct AccessKept(Option<imp::Held>);

impl Drop for AccessKept {
    fn drop(&mut self) {
        if let Some(held) = self.0.take() {
            imp::restore_access_time(&held);
        }
    }
}

/// When the entry at `path` was last written, asked of the entry itself — and,
/// for a link, of the link, not of what it points at.
///
/// The walk asks this of directories and links, which it does not otherwise
/// open: their directory entries carry a write time that NTFS brings up to
/// date lazily, and a tree built from them disagrees with the volume's own
/// record by milliseconds — enough to fail the rule that both scanners read
/// the same tree, and enough to make "last changed" a guess.
#[must_use]
pub fn modified_of(path: &Path) -> Option<SystemTime> {
    own(path).modified
}

/// What an entry says about itself, asked of the entry and not of what it
/// points at.
///
/// The walk asks this of every directory: its write time (see
/// [`modified_of`]) and which directory it is. The second is what lets a tree
/// that is kept up to date tell a folder that was written to from a folder
/// that was replaced by another of the same name — the first keeps its
/// contents, the second has to be read again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Own {
    pub modified: Option<SystemTime>,
    pub identity: Option<FileIdentity>,
}

/// Asks the entry at `path` what it says about itself. One open, two
/// questions.
#[must_use]
pub fn own(path: &Path) -> Own {
    imp::own(path)
}

/// `path` with every DOS short name in it spelled out: `C:\Users\RUNNER~1`
/// as `C:\Users\runneradmin`.
///
/// The change journal and every path the volume hands back use the long
/// names; a folder chosen through a short one would otherwise look like
/// another folder. `path` itself when it cannot be spelled out — it does not
/// exist, or the platform has no short names.
#[must_use]
pub fn long_path(path: &Path) -> std::path::PathBuf {
    imp::long_path(path).unwrap_or_else(|| path.to_path_buf())
}

/// `path` whole: from the top of its volume, with no `.` or `..` left in it
/// and nothing after its last name.
///
/// What a scan is given is written by whoever asked: `..`, `target\`, `D:`.
/// What the tree says of itself has to mean one folder wherever it is read:
/// the paths it hands out are opened verbatim, which takes `..` for a
/// name, and a rule of the reader's that keeps a folder names it whole. A
/// drive on its own is the drive, not the folder a shell was last in on it:
/// nobody who asks what fills `D:` means that one.
///
/// On a platform whose links make `..` a question for the volume, `..`
/// stays. `path` itself when there is no folder to start a relative one from.
#[must_use]
pub fn full_path(path: &Path) -> std::path::PathBuf {
    use std::path::Component;

    let mut components = path.components();
    if matches!((components.next(), components.next()), (Some(Component::Prefix(_)), None)) {
        let mut root = path.to_path_buf().into_os_string();
        root.push(std::path::MAIN_SEPARATOR_STR);
        return root.into();
    }
    let whole = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    // Built from its components again: a separator after the last name is not
    // one of them.
    whole.components().collect()
}

/// The folder `path` leads to, under its own name: a junction, a link, a
/// `subst` drive and a DOS short name followed to what they stand for.
///
/// For a door to ask before it scans. A rule of the reader's that keeps
/// `D:\Projects\app\target` keeps it however the way there was spelled, and
/// the place a folder is in is told by the path it really has. A folder on a
/// share stays as it was given, since its own name there is `\\server\…` and
/// the reader knows it by the letter; one that is not there stays too, to be
/// refused by the scan in the words it was asked for.
#[must_use]
pub fn real_path(path: &Path) -> std::path::PathBuf {
    let whole = full_path(path);
    std::fs::canonicalize(&whole).ok().and_then(|real| imp::plain(&real)).unwrap_or(whole)
}

/// A time as JSON carries it: milliseconds since the Unix epoch.
///
/// A time before 1970 is possible on a filesystem and every reader of the
/// number handles a negative one, so it is not discarded - only a value too
/// large for an `i64` of milliseconds is, and that is a clock, not a file.
#[must_use]
pub fn epoch_millis(time: SystemTime) -> Option<i64> {
    match time.duration_since(SystemTime::UNIX_EPOCH) {
        Ok(since) => i64::try_from(since.as_millis()).ok(),
        Err(before) => i64::try_from(before.duration().as_millis()).ok().map(|millis| -millis),
    }
}

/// Whether there is an entry at a path, as the volume answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Presence {
    /// There is, and this is its name as the volume holds it.
    ///
    /// Not always the name asked for. NTFS matches names regardless of case
    /// and answers to a DOS short name as well as the long one, so
    /// `C:\PROGRA~1` is there — as `Program Files`. A tree kept up to date by
    /// name has to know which name it is holding, or it adds a second node for
    /// one directory.
    Here(String),
    /// There is nothing there.
    Gone,
    /// The volume would not say — the directory cannot be listed, the path is
    /// malformed. Not the same as gone: a tree that removed what it could not
    /// see would shrink every time a protected folder changed.
    Unknown,
}

/// Whether the entry at `path` exists, and under which name.
#[must_use]
pub fn presence(path: &Path) -> Presence {
    imp::presence(path)
}

/// A `FILETIME` of this value is the Unix epoch: the hundreds of nanoseconds
/// between 1601-01-01 and 1970-01-01.
pub(crate) const UNIX_EPOCH_AS_FILETIME: u64 = 116_444_736_000_000_000;

/// A Windows `FILETIME` as a `SystemTime`, exactly.
///
/// Built by adding to the Unix epoch rather than going through seconds: a
/// `FILETIME` counts hundreds of nanoseconds, and a conversion that rounded to
/// anything coarser would make two scanners disagree about a timestamp both of
/// them read correctly. Shared by the walk and the MFT reader for that reason.
#[must_use]
pub(crate) fn filetime_to_system_time(filetime: u64) -> Option<SystemTime> {
    if filetime >= UNIX_EPOCH_AS_FILETIME {
        let since = filetime - UNIX_EPOCH_AS_FILETIME;
        SystemTime::UNIX_EPOCH.checked_add(Duration::from_secs(since / 10_000_000) + Duration::from_nanos((since % 10_000_000) * 100))
    } else {
        let before = UNIX_EPOCH_AS_FILETIME - filetime;
        SystemTime::UNIX_EPOCH.checked_sub(Duration::from_secs(before / 10_000_000) + Duration::from_nanos((before % 10_000_000) * 100))
    }
}

/// What identifies the file or directory at `path`, when the platform says.
///
/// The same question [`measure`] asks of every file, asked of one path. The MFT
/// reader uses it on the scan root to learn which record to start from, and
/// with it the volume serial every identity in the tree must carry.
#[must_use]
pub fn identity_of(path: &Path) -> Option<FileIdentity> {
    imp::interrogate(path)?.identity
}

/// Which file is at a path, how many names it has and what it occupies, as
/// the file itself says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Named {
    pub identity: Option<FileIdentity>,
    pub links: Option<u32>,
    pub allocated: Option<u64>,
}

/// Asks the file at `path` which file it is and how many names it has: what
/// linking a copy to the file kept checks before and after
/// ([`crate::duplicates::link`]). `None` when it cannot be opened at all.
#[must_use]
pub fn named(path: &Path) -> Option<Named> {
    imp::interrogate(path).map(|opened| Named {
        identity: opened.identity,
        links: opened.links,
        allocated: opened.allocated,
    })
}

/// What the attribute bits say about why a size is the number it is.
///
/// Read from the metadata the caller already has, with no handle: these are
/// flags on the directory entry.
///
/// One of them is not where it looks like it should be. A cloud placeholder is
/// marked on the volume with `REPARSE_POINT`, `SPARSE_FILE` and `OFFLINE` as
/// well — PowerShell shows all four — but Rust's `std` reports only
/// `RECALL_ON_DATA_ACCESS` to a caller: it resolves the reparse point and hands
/// back attributes with those bits cleared, through `metadata`,
/// `symlink_metadata` and a `DirEntry` alike. Measured on real OneDrive files,
/// 2026-09-20: 0x401620 as PowerShell reads it, 0x400020 as Rust does. So
/// `RECALL_ON_DATA_ACCESS` is the only bit that survives to here, and a
/// detection built on `OFFLINE` or on `REPARSE_POINT` would find nothing while
/// looking entirely correct.
#[must_use]
pub fn traits_of(metadata: &Metadata) -> Traits {
    imp::traits_of(metadata)
}

/// `FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS`: the bytes are somewhere else and
/// opening the file fetches them.
const RECALL_ON_DATA_ACCESS: u32 = 0x0040_0000;
/// `FILE_ATTRIBUTE_COMPRESSED`.
const COMPRESSED: u32 = 0x0000_0800;
/// `FILE_ATTRIBUTE_SPARSE_FILE`.
const SPARSE_FILE: u32 = 0x0000_0200;

/// What a set of Windows `FILE_ATTRIBUTE_*` bits says about a file's size.
///
/// The one reading of those bits both scanners share: the walk gets them from
/// the directory entry, the MFT reader from `$STANDARD_INFORMATION`, and a
/// second copy of this mapping would be a second opinion about what a
/// placeholder is. The numbers are spelled out rather than imported so the
/// MFT reader's tree assembly — pure arithmetic over records — builds and is
/// tested on every platform.
///
/// A placeholder is reported as a placeholder and not also as sparse. On the
/// volume it is both: the cloud filter keeps its bytes out by making the file
/// sparse. But the filter hides that bit from every process that has not
/// declared itself cloud-aware, so the walk never sees it, and the MFT reader,
/// which reads the record the filter never touches, always would. Sparseness is
/// the mechanism of a placeholder, not a second fact about it, and naming both
/// would make the two scanners disagree about one file.
#[must_use]
pub const fn traits_from_attributes(attributes: u32) -> Traits {
    let mut traits = Traits::none();
    let placeholder = attributes & RECALL_ON_DATA_ACCESS != 0;
    if placeholder {
        traits.insert(Traits::PLACEHOLDER);
    }
    if attributes & COMPRESSED != 0 {
        traits.insert(Traits::COMPRESSED);
    }
    if attributes & SPARSE_FILE != 0 && !placeholder {
        traits.insert(Traits::SPARSE);
    }
    traits
}

/// Whether this process runs with an administrator's token.
///
/// Asked of the token rather than inferred from membership of the
/// Administrators group: under UAC an administrator's ordinary processes carry a
/// filtered token, and only an elevated one may open a volume for reading. The
/// question the MFT reader needs answered is "may I", not "could I be allowed".
#[must_use]
pub fn is_elevated() -> bool {
    imp::is_elevated()
}

/// What one open handle was able to report.
///
/// Each field is separately optional: a volume can answer the size and refuse
/// the identity, and reporting an unknown as a default would turn "we could not
/// ask" into a fact the deduplication then acts on.
#[derive(Debug, Clone, Copy)]
struct Opened {
    /// The length of the file as the file itself reports it, rather than as a
    /// directory entry remembers it.
    logical: Option<u64>,
    allocated: Option<u64>,
    links: Option<u32>,
    identity: Option<FileIdentity>,
    modified: Option<SystemTime>,
    accessed: Option<SystemTime>,
}

/// The cluster size of the volume `path` sits on, when it can be determined.
#[must_use]
pub fn cluster_bytes_of(path: &Path) -> Option<u64> {
    imp::cluster_bytes_of(path)
}

/// How large a volume is and how much of it is free.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Space {
    pub total: u64,
    /// What the volume has free — not what a quota would leave this user:
    /// what it is compared against is the volume filling, which is the
    /// volume's.
    pub free: u64,
}

/// The size and free space of the volume `path` is on, when it can be read.
///
/// Any path on the volume will do, a folder being scanned as well as its
/// root. Not run on a window's thread: a disconnected network drive can take
/// seconds to answer.
#[must_use]
pub fn space_of(path: &Path) -> Option<Space> {
    imp::space_of(path)
}

#[cfg(windows)]
mod imp {
    use std::fs::Metadata;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_BASIC_INFO, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_ID_128, FILE_ID_INFO, FILE_SHARE_DELETE, FILE_SHARE_READ,
        FILE_SHARE_WRITE, FILE_STANDARD_INFO, FileBasicInfo, FileIdInfo, FileStandardInfo, GetDiskFreeSpaceExW, GetDiskFreeSpaceW,
        GetFileInformationByHandleEx, OPEN_EXISTING,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    use super::{FileIdentity, Opened};
    use crate::traits::Traits;

    /// A path as Windows wants it: UTF-16, NUL-terminated.
    fn wide(path: &Path) -> Vec<u16> {
        path.as_os_str().encode_wide().chain(std::iter::once(0)).collect()
    }

    /// An open handle that closes itself.
    ///
    /// A scan opens a handle per file and a leak would exhaust the process
    /// inside one directory of a system volume, so the close does not depend on
    /// every return path remembering it.
    struct Handle(HANDLE);

    impl Drop for Handle {
        fn drop(&mut self) {
            // SAFETY: the handle came from a successful `CreateFileW` and is
            // closed exactly once, here, because `Handle` is neither `Copy` nor
            // `Clone` and nothing else holds the value.
            #[allow(unsafe_code, reason = "a handle from CreateFileW has to be closed by hand")]
            unsafe {
                CloseHandle(self.0);
            }
        }
    }

    /// Opens `path` for metadata only.
    ///
    /// Zero desired access is what asks for "tell me about this, do not let me
    /// read it": it succeeds on files the caller has no read permission for,
    /// which on a system volume is a great many of them. Sharing everything
    /// means a file another process holds open — a log, a database, the page
    /// file — is still measurable rather than skipped. `BACKUP_SEMANTICS` is
    /// what allows a directory to be opened at all.
    fn open_for_metadata(path: &Path) -> Option<Handle> {
        let wide = wide(path);

        // SAFETY: `wide` is NUL-terminated and outlives the call; the two null
        // pointers are the documented "no security attributes, no template"
        // arguments.
        #[allow(unsafe_code, reason = "the size on disk needs a handle, and std will not open one without read access")]
        let handle = unsafe {
            CreateFileW(
                wide.as_ptr(),
                0,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                std::ptr::null(),
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS,
                std::ptr::null_mut(),
            )
        };

        (handle != INVALID_HANDLE_VALUE).then_some(Handle(handle))
    }

    /// Opens `path` once and asks it everything.
    ///
    /// Two queries through one handle. `FILE_STANDARD_INFO` carries the
    /// allocated size *and* the link count — the second one arrives free,
    /// which is why hard links cost this scan no extra syscall — and
    /// `FILE_ID_INFO` carries the identity that says which names are the same
    /// bytes.
    pub(super) fn interrogate(path: &Path) -> Option<Opened> {
        let handle = open_for_metadata(path)?;

        let mut standard = FILE_STANDARD_INFO {
            AllocationSize: 0,
            EndOfFile: 0,
            NumberOfLinks: 0,
            DeletePending: false,
            Directory: false,
        };

        // SAFETY: `handle` is open for the duration of the call, `standard` is a
        // valid writable `FILE_STANDARD_INFO`, and the size passed is that
        // struct's own size. The function writes only through that pointer.
        #[allow(unsafe_code, reason = "AllocationSize and NumberOfLinks are not exposed by std and never will be")]
        let standard_ok = unsafe {
            GetFileInformationByHandleEx(
                handle.0,
                FileStandardInfo,
                std::ptr::from_mut(&mut standard).cast(),
                u32::try_from(size_of::<FILE_STANDARD_INFO>()).ok()?,
            )
        };

        let (logical, allocated, links) = if standard_ok == 0 {
            (None, None, None)
        } else {
            (
                u64::try_from(standard.EndOfFile).ok(),
                // `AllocationSize` is signed in the header and never negative in
                // practice; a negative value would mean a corrupt answer, and
                // guessing is worse than falling back to the cluster rounding.
                u64::try_from(standard.AllocationSize).ok(),
                Some(standard.NumberOfLinks),
            )
        };

        let (modified, accessed) = times(&handle);
        Some(Opened {
            logical,
            allocated,
            links,
            identity: identity(&handle),
            modified,
            accessed,
        })
    }

    /// What `FILE_BASIC_INFO` reports through an open handle, as raw
    /// `FILETIME`s: `None` when the handle would not say.
    fn basic(handle: &Handle) -> Option<FILE_BASIC_INFO> {
        let mut basic = FILE_BASIC_INFO {
            CreationTime: 0,
            LastAccessTime: 0,
            LastWriteTime: 0,
            ChangeTime: 0,
            FileAttributes: 0,
        };
        // SAFETY: `handle` is open for the call, `basic` is a valid writable
        // `FILE_BASIC_INFO` and its own size is passed.
        #[allow(unsafe_code, reason = "a file's own times need a handle query std does not expose")]
        let ok = unsafe {
            GetFileInformationByHandleEx(
                handle.0,
                FileBasicInfo,
                std::ptr::from_mut(&mut basic).cast(),
                u32::try_from(size_of::<FILE_BASIC_INFO>()).ok()?,
            )
        };
        (ok != 0).then_some(basic)
    }

    /// The write time and the last access time `FILE_BASIC_INFO` reports
    /// through an open handle - one query for both. An access time of zero
    /// is a volume that does not keep one, not a file opened in 1601.
    fn times(handle: &Handle) -> (Option<std::time::SystemTime>, Option<std::time::SystemTime>) {
        let Some(basic) = basic(handle) else {
            return (None, None);
        };
        let time = |filetime: i64| u64::try_from(filetime).ok().and_then(super::filetime_to_system_time);
        let accessed = if basic.LastAccessTime == 0 { None } else { time(basic.LastAccessTime) };
        (time(basic.LastWriteTime), accessed)
    }

    /// The identity `FILE_ID_INFO` reports through an open handle.
    fn identity(handle: &Handle) -> Option<FileIdentity> {
        let mut id = FILE_ID_INFO {
            VolumeSerialNumber: 0,
            FileId: FILE_ID_128 { Identifier: [0; 16] },
        };
        // SAFETY: `handle` is open for the call, `id` is a valid writable
        // `FILE_ID_INFO` and its own size is passed.
        #[allow(unsafe_code, reason = "the identity that says two names are one file is not exposed by std")]
        let ok = unsafe {
            GetFileInformationByHandleEx(
                handle.0,
                FileIdInfo,
                std::ptr::from_mut(&mut id).cast(),
                u32::try_from(size_of::<FILE_ID_INFO>()).ok()?,
            )
        };
        (ok != 0).then(|| FileIdentity {
            volume: id.VolumeSerialNumber,
            // The 128-bit id is bytes in the header, little-endian on every
            // Windows target. Read as one number so a comparison is one
            // instruction rather than a slice walk, four million times over.
            file: u128::from_le_bytes(id.FileId.Identifier),
        })
    }

    pub(super) fn own(path: &Path) -> super::Own {
        let wide = wide(path);
        // SAFETY: as in `open_for_metadata`. `OPEN_REPARSE_POINT` opens a link
        // itself rather than what it points at, which is the entry the walk
        // reports.
        #[allow(unsafe_code, reason = "a directory's own write time needs a handle std will not open")]
        let handle = unsafe {
            CreateFileW(
                wide.as_ptr(),
                0,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                std::ptr::null(),
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
                std::ptr::null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return super::Own {
                modified: None,
                identity: None,
            };
        }
        let handle = Handle(handle);
        super::Own {
            modified: times(&handle).0,
            identity: identity(&handle),
        }
    }

    pub(super) fn overlaid(path: &Path) -> bool {
        use windows_sys::Win32::Storage::FileSystem::WofIsExternalFile;

        let wide = wide(path);
        let mut external: windows_sys::core::BOOL = 0;
        // SAFETY: `wide` is NUL-terminated and outlives the call; `external`
        // is a valid writable BOOL, and the three null pointers are the
        // documented "not asked for" for the provider and its details.
        #[allow(unsafe_code, reason = "whether the overlay filter keeps a file is not exposed by std")]
        let result = unsafe {
            WofIsExternalFile(
                wide.as_ptr(),
                &raw mut external,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        result >= 0 && external != 0
    }

    /// A file opened to put its access time back, and the time.
    pub(super) struct Held {
        handle: Handle,
        accessed: i64,
    }

    pub(super) fn hold_access_time(path: &Path) -> Option<Held> {
        use windows_sys::Win32::Storage::FileSystem::{FILE_READ_ATTRIBUTES, FILE_WRITE_ATTRIBUTES};

        let wide = wide(path);
        // SAFETY: as in `open_for_metadata`; the access asked is only the
        // attributes, which is what reading and writing a time needs.
        #[allow(unsafe_code, reason = "putting a time back needs a handle std will not open")]
        let handle = unsafe {
            CreateFileW(
                wide.as_ptr(),
                FILE_READ_ATTRIBUTES | FILE_WRITE_ATTRIBUTES,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                std::ptr::null(),
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS,
                std::ptr::null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return None;
        }
        let handle = Handle(handle);
        let accessed = basic(&handle)?.LastAccessTime;
        // Zero is a volume that keeps no time: there is nothing to put back.
        (accessed != 0).then_some(Held { handle, accessed })
    }

    pub(super) fn restore_access_time(held: &Held) {
        use windows_sys::Win32::Foundation::FILETIME;
        use windows_sys::Win32::Storage::FileSystem::SetFileTime;

        #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation, reason = "a FILETIME is the i64 split into halves")]
        let time = FILETIME {
            dwLowDateTime: held.accessed as u32,
            dwHighDateTime: (held.accessed >> 32) as u32,
        };
        // SAFETY: the handle is open with the right to write attributes;
        // `time` outlives the call, and the null pointers leave the other two
        // times as they are.
        #[allow(unsafe_code, reason = "putting a time back is not exposed by std")]
        unsafe {
            SetFileTime(held.handle.0, std::ptr::null(), &raw const time, std::ptr::null());
        }
    }

    pub(super) fn access_times_kept(path: &Path) -> bool {
        let Some((filesystem, _)) = crate::mft::volume::describe(path) else {
            return false;
        };
        // Bit 0 of the NTFS value is "disabled" in all four of its forms:
        // 0 and 1 set by hand, 0x8000_0002 and 0x8000_0003 chosen by the
        // system. ReFS's is plainly 0 or 1. A value that is not there is the
        // default of a Windows old enough not to write it: disabled.
        match filesystem.as_str() {
            "NTFS" => setting("NtfsDisableLastAccessUpdate").is_some_and(|value| value & 1 == 0),
            "ReFS" => setting("RefsDisableLastAccessUpdate") == Some(0),
            _ => false,
        }
    }

    /// A DWORD under `HKLM\SYSTEM\CurrentControlSet\Control\FileSystem`, the
    /// key every filesystem setting is under.
    pub(super) fn setting(name: &str) -> Option<u32> {
        use windows_sys::Win32::Foundation::ERROR_SUCCESS;
        use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RegGetValueW};

        let key: Vec<u16> = "SYSTEM\\CurrentControlSet\\Control\\FileSystem".encode_utf16().chain(Some(0)).collect();
        let value: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
        let mut data: u32 = 0;
        let mut bytes = u32::try_from(size_of::<u32>()).ok()?;
        // SAFETY: both names end in a zero; `data` is a writable u32 and
        // `bytes` says how large it is.
        #[allow(unsafe_code, reason = "a filesystem setting is in the registry, which std does not read")]
        let status = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                key.as_ptr(),
                value.as_ptr(),
                RRF_RT_REG_DWORD,
                std::ptr::null_mut(),
                std::ptr::from_mut(&mut data).cast(),
                &raw mut bytes,
            )
        };
        (status == ERROR_SUCCESS).then_some(data)
    }

    pub(super) fn long_path(path: &Path) -> Option<std::path::PathBuf> {
        use std::os::windows::ffi::OsStringExt as _;
        use windows_sys::Win32::Storage::FileSystem::GetLongPathNameW;

        let wide = wide(path);
        let mut buffer = vec![0_u16; 1024];
        loop {
            // SAFETY: `wide` is NUL-terminated and outlives the call; `buffer`
            // is writable for the length passed.
            #[allow(unsafe_code, reason = "a path's long spelling is not exposed by std")]
            let length = unsafe { GetLongPathNameW(wide.as_ptr(), buffer.as_mut_ptr(), u32::try_from(buffer.len()).ok()?) };
            let length = usize::try_from(length).ok()?;
            if length == 0 {
                return None;
            }
            if length < buffer.len() {
                return Some(std::path::PathBuf::from(std::ffi::OsString::from_wide(&buffer[..length])));
            }
            // Too small: the call said how much it needs, NUL included.
            buffer.resize(length, 0);
        }
    }

    pub(super) fn presence(path: &Path) -> super::Presence {
        use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, GetLastError};
        use windows_sys::Win32::Storage::FileSystem::{FindClose, FindExInfoBasic, FindExSearchNameMatch, FindFirstFileExW, WIN32_FIND_DATAW};

        // Verbatim, so a path past MAX_PATH is asked about rather than refused
        // with an error that reads as "not found".
        let Some(wide) = verbatim(path) else {
            return super::Presence::Unknown;
        };
        // SAFETY: an all-zero `WIN32_FIND_DATAW` is a valid value of a plain
        // struct of integers and arrays.
        #[allow(unsafe_code, reason = "a plain C struct is filled in by the call")]
        let mut found: WIN32_FIND_DATAW = unsafe { std::mem::zeroed() };
        // SAFETY: `wide` is NUL-terminated and outlives the call; `found` is a
        // valid writable `WIN32_FIND_DATAW`, which is what `FindExInfoBasic`
        // writes; the null filter and zero flags are the documented defaults.
        #[allow(unsafe_code, reason = "the name an entry has on the volume is not exposed by std")]
        let search = unsafe {
            FindFirstFileExW(
                wide.as_ptr(),
                FindExInfoBasic,
                std::ptr::from_mut(&mut found).cast(),
                FindExSearchNameMatch,
                std::ptr::null(),
                0,
            )
        };
        if search == INVALID_HANDLE_VALUE {
            // SAFETY: reads the calling thread's last error, nothing else.
            #[allow(unsafe_code, reason = "the reason a search failed is only in the thread's last error")]
            let error = unsafe { GetLastError() };
            return if error == ERROR_FILE_NOT_FOUND || error == ERROR_PATH_NOT_FOUND {
                super::Presence::Gone
            } else {
                super::Presence::Unknown
            };
        }
        // SAFETY: `search` came from a successful `FindFirstFileExW` and is
        // closed once, here.
        #[allow(unsafe_code, reason = "a search handle has to be closed by hand")]
        unsafe {
            FindClose(search);
        }
        let end = found.cFileName.iter().position(|&unit| unit == 0).unwrap_or(found.cFileName.len());
        super::Presence::Here(String::from_utf16_lossy(&found.cFileName[..end]))
    }

    /// A verbatim path on a drive - `\\?\C:\…`, as the volume spells one out
    /// - as everyone writes it. `None` for any other.
    pub(super) fn plain(verbatim: &Path) -> Option<std::path::PathBuf> {
        use std::path::{Component, Prefix};

        let mut components = verbatim.components();
        let Component::Prefix(prefix) = components.next()? else {
            return None;
        };
        let Prefix::VerbatimDisk(letter) = prefix.kind() else {
            return None;
        };
        let mut plain = std::path::PathBuf::from(format!("{}:\\", char::from(letter)));
        plain.extend(components.filter(|component| matches!(component, Component::Normal(_))));
        Some(plain)
    }

    /// `path` as a verbatim wide string: `\\?\C:\…`, `\\?\UNC\server\…`.
    ///
    /// `None` for a relative path or one with `.` or `..` in it, which a
    /// verbatim path would take literally.
    fn verbatim(path: &Path) -> Option<Vec<u16>> {
        use std::os::windows::ffi::OsStrExt as _;
        use std::path::{Component, Prefix};

        let mut out: Vec<u16> = Vec::new();
        let mut components = path.components();
        match components.next()? {
            Component::Prefix(prefix) => match prefix.kind() {
                Prefix::Disk(letter) => out.extend(format!("\\\\?\\{}:", char::from(letter)).encode_utf16()),
                Prefix::UNC(server, share) => {
                    out.extend("\\\\?\\UNC\\".encode_utf16());
                    out.extend(server.encode_wide());
                    out.push(u16::from(b'\\'));
                    out.extend(share.encode_wide());
                }
                // Already verbatim, or a device path: taken as it is.
                _ => out.extend(prefix.as_os_str().encode_wide()),
            },
            _ => return None,
        }
        for component in components {
            match component {
                Component::RootDir => {}
                Component::Normal(name) => {
                    out.push(u16::from(b'\\'));
                    out.extend(name.encode_wide());
                }
                _ => return None,
            }
        }
        out.push(0);
        Some(out)
    }

    /// What the attribute bits say. See [`super::traits_of`] for why
    /// `RECALL_ON_DATA_ACCESS` is the only cloud bit that reaches here.
    pub(super) fn traits_of(metadata: &Metadata) -> Traits {
        use std::os::windows::fs::MetadataExt as _;

        super::traits_from_attributes(metadata.file_attributes())
    }

    pub(super) fn is_elevated() -> bool {
        let mut token: HANDLE = std::ptr::null_mut();
        // SAFETY: `GetCurrentProcess` returns a pseudo-handle that needs no
        // closing; `token` is a valid out-parameter the call writes once.
        #[allow(unsafe_code, reason = "whether the token is elevated is not exposed by std")]
        let opened = unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut token) };
        if opened == 0 {
            return false;
        }
        let token = Handle(token);

        let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut written: u32 = 0;
        // SAFETY: `token` is open for the call, `elevation` is a valid writable
        // `TOKEN_ELEVATION` and its own size is passed.
        #[allow(unsafe_code, reason = "whether the token is elevated is not exposed by std")]
        let asked = unsafe {
            GetTokenInformation(
                token.0,
                TokenElevation,
                std::ptr::from_mut(&mut elevation).cast(),
                u32::try_from(size_of::<TOKEN_ELEVATION>()).unwrap_or(0),
                &raw mut written,
            )
        };
        asked != 0 && elevation.TokenIsElevated != 0
    }

    pub(super) fn cluster_bytes_of(path: &Path) -> Option<u64> {
        // `GetDiskFreeSpaceW` wants a root: `C:\`, not the directory being
        // scanned.
        let root = root_of(path)?;
        let wide = wide(&root);

        let mut sectors_per_cluster: u32 = 0;
        let mut bytes_per_sector: u32 = 0;
        let mut free_clusters: u32 = 0;
        let mut total_clusters: u32 = 0;

        // SAFETY: `wide` is NUL-terminated and outlives the call; the four
        // out-parameters are valid writable u32s. The function writes only
        // through them.
        #[allow(unsafe_code, reason = "the cluster size of a volume is not exposed by std")]
        let ok = unsafe {
            GetDiskFreeSpaceW(
                wide.as_ptr(),
                &raw mut sectors_per_cluster,
                &raw mut bytes_per_sector,
                &raw mut free_clusters,
                &raw mut total_clusters,
            )
        };

        if ok == 0 {
            return None;
        }

        let cluster = u64::from(sectors_per_cluster) * u64::from(bytes_per_sector);
        (cluster > 0).then_some(cluster)
    }

    pub(super) fn space_of(path: &Path) -> Option<super::Space> {
        let wide = wide(path);
        let mut free_to_caller: u64 = 0;
        let mut total: u64 = 0;
        let mut free: u64 = 0;

        // SAFETY: `wide` is NUL-terminated and outlives the call; the three
        // out-parameters are valid writable u64s, written only through those
        // pointers.
        #[allow(unsafe_code, reason = "the free space of a volume is not exposed by std")]
        let ok = unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &raw mut free_to_caller, &raw mut total, &raw mut free) };
        (ok != 0).then_some(super::Space { total, free })
    }

    /// The volume root a path sits on: `D:\work\demo` becomes `D:\`.
    fn root_of(path: &Path) -> Option<std::path::PathBuf> {
        use std::path::Component;

        let mut components = path.components();
        match components.next()? {
            // A drive letter, a UNC share or a verbatim path: the prefix plus a
            // separator is the root.
            Component::Prefix(prefix) => {
                let mut root = std::path::PathBuf::from(prefix.as_os_str());
                root.push(std::path::MAIN_SEPARATOR_STR);
                Some(root)
            }
            _ => None,
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use std::fs::Metadata;
    use std::path::Path;

    use super::{FileIdentity, Opened};
    use crate::traits::Traits;

    // `st_blocks` counts 512-byte units by POSIX definition, whatever the
    // filesystem's own block size is — and it is the real answer, sparse ranges
    // and all. The link count and the inode come out of the same `stat`, so Unix
    // needs no handle at all.
    //
    // Windows is the product's target, but the walk is the portable half of
    // ADR 0001 and it should be honest wherever it runs — which is also what
    // lets the deduplication be tested in CI, where the runners are Linux.
    #[cfg(unix)]
    pub(super) fn interrogate(path: &Path) -> Option<Opened> {
        use std::os::unix::fs::MetadataExt as _;

        // `symlink_metadata` rather than `metadata`: a symlink's own identity is
        // its own, and following it here would make a link look like a second
        // name for its target.
        let metadata = std::fs::symlink_metadata(path).ok()?;
        Some(Opened {
            modified: metadata.modified().ok(),
            accessed: metadata.accessed().ok(),
            logical: Some(metadata.len()),
            allocated: Some(metadata.blocks() * 512),
            links: u32::try_from(metadata.nlink()).ok(),
            identity: Some(FileIdentity {
                volume: metadata.dev(),
                file: u128::from(metadata.ino()),
            }),
        })
    }

    // Neither Windows nor Unix: there is no portable way to ask, so the caller
    // falls back to rounding up to a cluster rather than being told a number
    // that was not measured.
    #[cfg(not(unix))]
    pub(super) fn interrogate(_path: &Path) -> Option<Opened> {
        None
    }

    // Compression and sparseness are filesystem-specific and not in `Metadata`
    // anywhere but Windows. Reporting none is the truth: nothing was measured.
    pub(super) fn traits_of(_metadata: &Metadata) -> Traits {
        Traits::none()
    }

    pub(super) fn cluster_bytes_of(_path: &Path) -> Option<u64> {
        None
    }

    // `statvfs` is libc's, not std's; off Windows nothing forecasts yet.
    pub(super) const fn space_of(_path: &Path) -> Option<super::Space> {
        None
    }

    // `lstat` reads the inode, which is the truth already: there is no second
    // copy in the directory to lag behind it.
    pub(super) fn own(path: &Path) -> super::Own {
        let metadata = std::fs::symlink_metadata(path).ok();
        super::Own {
            modified: metadata.as_ref().and_then(|metadata| metadata.modified().ok()),
            identity: metadata.as_ref().and_then(identity),
        }
    }

    #[cfg(unix)]
    fn identity(metadata: &Metadata) -> Option<FileIdentity> {
        use std::os::unix::fs::MetadataExt as _;

        Some(FileIdentity {
            volume: metadata.dev(),
            file: u128::from(metadata.ino()),
        })
    }

    #[cfg(not(unix))]
    fn identity(_metadata: &Metadata) -> Option<FileIdentity> {
        None
    }

    // No short names: a path is spelled one way.
    // A path the volume spelled out is already written as everyone writes it.
    pub(super) fn plain(real: &Path) -> Option<std::path::PathBuf> {
        Some(real.to_path_buf())
    }

    pub(super) const fn long_path(_path: &Path) -> Option<std::path::PathBuf> {
        None
    }

    // A name is matched exactly here, so the name asked for is the name held.
    pub(super) fn presence(path: &Path) -> super::Presence {
        match std::fs::symlink_metadata(path) {
            Ok(_) => path
                .file_name()
                .map_or(super::Presence::Unknown, |name| super::Presence::Here(name.to_string_lossy().into_owned())),
            Err(error) if matches!(error.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory) => super::Presence::Gone,
            Err(_) => super::Presence::Unknown,
        }
    }

    // There is no MFT to read here, so there is nothing elevation would buy.
    pub(super) const fn is_elevated() -> bool {
        false
    }

    // The Windows Overlay Filter is Windows'.
    pub(super) const fn overlaid(_path: &Path) -> bool {
        false
    }

    // Whether a mount keeps access times is in its options (`noatime`,
    // `relatime`), which std does not read; off Windows nothing is claimed.
    pub(super) const fn access_times_kept(_path: &Path) -> bool {
        false
    }

    /// Nothing is held where no access time is read.
    pub(super) struct Held;

    pub(super) const fn hold_access_time(_path: &Path) -> Option<Held> {
        None
    }

    pub(super) const fn restore_access_time(_held: &Held) {}
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;

    use super::*;

    fn write(dir: &Path, name: &str, bytes: usize) -> std::path::PathBuf {
        let path = dir.join(name);
        let mut file = std::fs::File::create(&path).expect("create");
        file.write_all(&vec![b'x'; bytes]).expect("write");
        file.sync_all().expect("sync");
        path
    }

    #[test]
    fn a_path_is_made_whole_before_anything_is_read_under_it() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let root: std::path::PathBuf = dir.path().components().collect();
        assert_eq!(full_path(&root), root, "a whole path is left as it is");
        assert_eq!(full_path(&root.join("inner").join("")), root.join("inner"), "nothing after the last name");
        assert_eq!(full_path(Path::new(".")), std::env::current_dir().expect("a current directory"));
        assert!(full_path(Path::new("target")).is_absolute());
        #[cfg(windows)]
        assert_eq!(full_path(&root.join("inner").join("..").join("other")), root.join("other"));
    }

    #[cfg(windows)]
    #[test]
    fn a_drive_on_its_own_is_the_drive() {
        // `D:` is where a shell last was on D:, to Windows; to whoever asks
        // what fills it, or cleans it, it is D:.
        assert_eq!(full_path(Path::new("C:")), Path::new("C:\\"));
        assert_eq!(full_path(Path::new("C:\\")), Path::new("C:\\"));
        assert_eq!(real_path(Path::new("C:")), Path::new("C:\\"));
    }

    #[test]
    fn a_folder_reached_by_a_link_is_the_folder() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let there = dir.path().join("there");
        std::fs::create_dir(&there).expect("create");
        let link = dir.path().join("link");
        #[cfg(windows)]
        {
            // A junction: the one link to a folder any account may make.
            let made = std::process::Command::new("cmd")
                .args(["/c", "mklink", "/J"])
                .args([&link, &there])
                .output()
                .expect("cmd runs");
            assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stderr));
        }
        #[cfg(not(windows))]
        std::os::unix::fs::symlink(&there, &link).expect("link");

        assert_eq!(real_path(&link), real_path(&there));
        assert!(real_path(&link).ends_with("there"));
        assert!(!real_path(&link).to_string_lossy().starts_with(r"\\?\"), "written as everyone writes it");
        let nowhere = dir.path().join("nowhere");
        assert_eq!(
            real_path(&nowhere),
            full_path(&nowhere),
            "what is not there is refused later, as it was asked for"
        );
    }

    #[test]
    fn a_time_before_the_epoch_is_a_time() {
        let epoch = SystemTime::UNIX_EPOCH;
        assert_eq!(epoch_millis(epoch + Duration::from_millis(1500)), Some(1500));
        assert_eq!(epoch_millis(epoch - Duration::from_millis(1500)), Some(-1500));
    }

    #[cfg(windows)]
    #[test]
    fn a_folder_answers_for_the_space_of_its_volume() {
        // A folder, not a root: the pace of a scanned folder is set against
        // the volume it is on.
        let dir = tempfile::tempdir().expect("tempdir");
        let space = space_of(dir.path()).expect("a local volume says how full it is");
        assert!(space.total > 0);
        assert!(space.free <= space.total);
        assert_eq!(space_of(&dir.path().join("not-there")), None, "a path that is not there is not a volume");
    }

    #[test]
    #[cfg(windows)]
    fn a_file_that_spills_past_a_cluster_is_measured_at_the_next_one() {
        // The case that caught `GetCompressedFileSizeW` out: 5000 bytes on a
        // 4 KiB volume occupy 8192. That call returned 5000 — the logical size
        // it was chosen to replace — and only a compressed fixture would have
        // shown the difference. Measured against the volume's own cluster size
        // rather than against 4096, so the test is right on a volume formatted
        // differently.
        let dir = tempfile::tempdir().expect("a temporary directory");
        let cluster = cluster_bytes_of(dir.path()).expect("a Windows volume knows its cluster size");

        #[allow(clippy::cast_possible_truncation, reason = "a cluster size fits in a usize on every machine this runs on")]
        let spill = (cluster + cluster / 4) as usize;
        let path = write(dir.path(), "spill.bin", spill);

        let metadata = std::fs::metadata(&path).expect("metadata");
        let size = measure(&path, &metadata, cluster).size;

        assert_eq!(size.logical, spill as u64);
        assert_eq!(
            size.allocated,
            cluster * 2,
            "a file of {spill} bytes on a volume of {cluster}-byte clusters occupies two of them"
        );
    }

    #[test]
    fn a_file_never_reports_as_occupying_less_than_nothing() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let path = write(dir.path(), "tiny.bin", 1);

        let metadata = std::fs::metadata(&path).expect("metadata");
        let size = measure(&path, &metadata, ASSUMED_CLUSTER_BYTES).size;

        assert_eq!(size.logical, 1);
        // Deliberately not asserting a whole cluster: NTFS stores a file this
        // small inside its MFT record, where it occupies 8 bytes rather than
        // 4096, and that is the true answer. Rounding it up would overstate a
        // directory of many tiny files by forty times.
        assert!(size.allocated >= size.logical, "{} on disk for {} bytes", size.allocated, size.logical);
    }

    #[test]
    fn an_empty_file_reads_as_empty() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let path = write(dir.path(), "empty.bin", 0);

        let metadata = std::fs::metadata(&path).expect("metadata");
        let size = measure(&path, &metadata, ASSUMED_CLUSTER_BYTES).size;
        assert_eq!(size.logical, 0);
        assert_eq!(
            size.allocated, 0,
            "an empty file occupies nothing, and rounding it up to a cluster would invent bytes"
        );
    }

    #[test]
    fn a_file_held_open_by_someone_else_is_still_measurable() {
        // A scan of a system volume meets log files, databases and the page
        // file, all held open. Opening with zero desired access and full
        // sharing is what keeps them from becoming holes in the total.
        let dir = tempfile::tempdir().expect("a temporary directory");
        let path = write(dir.path(), "held.bin", 9000);

        let held = std::fs::OpenOptions::new().read(true).write(true).open(&path).expect("hold the file open");

        let metadata = std::fs::metadata(&path).expect("metadata");
        let size = measure(&path, &metadata, ASSUMED_CLUSTER_BYTES).size;
        assert_eq!(size.logical, 9000);
        assert!(size.allocated >= 9000, "a file held open came back as {} bytes on disk", size.allocated);

        drop(held);
    }

    #[test]
    fn a_missing_file_falls_back_to_the_cluster_rounding() {
        // The platform call fails; the caller still gets a number, and it is
        // the honest approximation rather than the logical size dressed up.
        let path = Path::new("no-such-file-anywhere.bin");
        let dir = tempfile::tempdir().expect("a temporary directory");
        let real = dir.path().join("real.bin");
        std::fs::write(&real, vec![0_u8; 100]).expect("write");
        let metadata = std::fs::metadata(&real).expect("metadata");

        let size = measure(path, &metadata, ASSUMED_CLUSTER_BYTES).size;
        assert_eq!(size.logical, 100);
        assert_eq!(size.allocated, ASSUMED_CLUSTER_BYTES);
    }

    #[test]
    #[cfg(windows)]
    fn a_volume_reports_its_cluster_size() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let cluster = cluster_bytes_of(dir.path()).expect("a Windows volume knows its cluster size");
        assert!(cluster.is_power_of_two(), "a cluster size of {cluster} is not a power of two");
        assert!(
            (512..=2_097_152).contains(&cluster),
            "a cluster size of {cluster} is outside what NTFS supports"
        );
    }

    #[test]
    #[cfg(windows)]
    fn a_file_the_overlay_keeps_compressed_says_so_and_a_plain_one_does_not() {
        // `compact /exe` is Windows' own compression, and the filter hides
        // every bit that would say so: without the question, this file reads
        // as plain and occupies a fifth of its size.
        let dir = tempfile::tempdir().expect("a temporary directory");
        let overlaid = dir.path().join("overlaid.bin");
        std::fs::write(&overlaid, b"abcdefgh".repeat(100_000)).expect("write");
        let plain = write(dir.path(), "plain.bin", 800_000);
        let status = std::process::Command::new("compact")
            .args(["/c", "/q", "/exe:xpress4k"])
            .arg(&overlaid)
            .stdout(std::process::Stdio::null())
            .status()
            .expect("compact runs");
        assert!(status.success());

        let measured = measure(&overlaid, &std::fs::metadata(&overlaid).expect("metadata"), ASSUMED_CLUSTER_BYTES);
        assert!(measured.size.allocated < measured.size.logical, "{:?}", measured.size);
        assert_eq!(measured.traits, Traits::COMPRESSED);
        let measured = measure(&plain, &std::fs::metadata(&plain).expect("metadata"), ASSUMED_CLUSTER_BYTES);
        assert_eq!(measured.traits, Traits::none());
    }

    #[test]
    #[cfg(windows)]
    fn a_file_says_when_it_was_opened_and_midda_reading_it_does_not_change_that() {
        use std::fs::FileTimes;
        use std::io::Read as _;

        let dir = tempfile::tempdir().expect("a temporary directory");
        let path = write(dir.path(), "shortcut.lnk", 5000);
        let opened = SystemTime::UNIX_EPOCH + Duration::from_secs(1_650_000_000);
        std::fs::File::options()
            .write(true)
            .open(&path)
            .and_then(|file| file.set_times(FileTimes::new().set_accessed(opened)))
            .expect("set the access time");
        let accessed = || measure(&path, &std::fs::metadata(&path).expect("metadata"), ASSUMED_CLUSTER_BYTES).accessed;
        assert_eq!(accessed(), Some(opened), "the handle says when the file was opened");

        {
            let _kept = keeping_access_time(&path);
            let mut bytes = Vec::new();
            std::fs::File::open(&path).and_then(|mut file| file.read_to_end(&mut bytes)).expect("read");
        }
        assert_eq!(accessed(), Some(opened), "a read midda makes is not an opening");

        if access_times_kept(&path) {
            // The guard is what kept it: the same read without it moves the
            // time, where the volume keeps one.
            let mut bytes = Vec::new();
            std::fs::File::open(&path).and_then(|mut file| file.read_to_end(&mut bytes)).expect("read");
            assert_ne!(accessed(), Some(opened), "an ordinary read is an opening");
        }
    }

    #[test]
    fn attribute_bits_read_as_the_same_traits_for_both_scanners() {
        assert_eq!(traits_from_attributes(0x20), Traits::none(), "an archive bit explains nothing");
        assert_eq!(traits_from_attributes(COMPRESSED), Traits::COMPRESSED);
        assert_eq!(traits_from_attributes(SPARSE_FILE), Traits::SPARSE);
        assert_eq!(traits_from_attributes(COMPRESSED | SPARSE_FILE), Traits::COMPRESSED | Traits::SPARSE);
    }

    #[test]
    fn a_placeholder_reads_the_same_with_its_hidden_bits_as_without_them() {
        // Measured 2026-09-20 on real OneDrive files: 0x401620 on the volume,
        // 0x400020 through the cloud filter. The walk sees the second and the
        // MFT reader the first; both must come out as one placeholder.
        assert_eq!(traits_from_attributes(0x0040_1620), Traits::PLACEHOLDER);
        assert_eq!(traits_from_attributes(0x0040_0020), Traits::PLACEHOLDER);
    }

    #[test]
    #[cfg(not(windows))]
    fn nothing_is_elevated_where_there_is_no_mft() {
        assert!(!is_elevated());
    }

    #[test]
    fn a_second_name_reports_the_length_the_file_has_now() {
        // Written through one name, read through the other: the second name's
        // directory entry may still hold the length from before the write.
        let dir = tempfile::tempdir().expect("a temporary directory");
        let first = write(dir.path(), "first.bin", 100);
        let second = dir.path().join("second.bin");
        std::fs::hard_link(&first, &second).expect("link");
        std::fs::write(&first, vec![b'y'; 70_000]).expect("grow through the first name");

        let entry = std::fs::read_dir(dir.path())
            .expect("read the directory")
            .map(|entry| entry.expect("an entry"))
            .find(|entry| entry.file_name() == "second.bin")
            .expect("the second name is listed");
        let metadata = entry.metadata().expect("the entry's metadata");
        let size = measure(&second, &metadata, ASSUMED_CLUSTER_BYTES).size;
        assert_eq!(size.logical, 70_000, "the directory entry said {}", metadata.len());
    }
}
