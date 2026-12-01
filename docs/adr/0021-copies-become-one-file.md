# 0021 — Copies become one file

Date: 2026-12-01
Status: accepted

## Context

A disk holds copies nobody meant to keep twice: a photo library copied to a
second folder "to be safe", an archive downloaded again, the same dataset
in three working copies, a video exported to two places. Each copy takes its
own space, and a disk analyzer that says "this folder is large" says nothing
of half of it being somewhere else as well.

The usual answer is a list of duplicates and a button that deletes all but
one. midda does not delete what no rule explains (ADR 0012), and a copy has
no rule: midda cannot say which of two paths a program, a script or a habit
opens. Deleting the "wrong" one breaks whatever opened it, and the reader
learns which one that was when it breaks.

NTFS has a third way. A file can have several names (ADR 0005): a hard link
is a second name for the same bytes, and the bytes go only when the last
name does. Replacing a copy with a second name of the file kept gives back
what the copy took, and both paths still open the same contents.

Linking has a price, and it is the reason this is a decision. Two names are
one file: what a program writes through one name is in the other, and the
dates, attributes and permissions are the file's, not the name's. A
document edited in one place is edited in both. An updater that writes a
program's library in place writes the other program's too.

## Decision

**A copy is never deleted; it is made a second name of the file kept.** One
way, not a choice between linking and deleting: linking frees the same space
and breaks no path, and deleting a copy is something the reader can do in
Explorer for the copies they know to be unused.

**Only the reader's own files are looked at:** documents, media,
development and what midda does not recognise - the same set of consumers a
working copy is looked for in (ADR 0020). What Windows, a program, a game,
a browser or a virtual disk keeps is theirs; linked, it would be written
through by whatever writes the other name. Nothing a rule claims whole is
looked into: a copy inside a `node_modules` goes with the `node_modules`.
A file in the cloud is never read, since reading downloads it. A second
name of a file is the same file, counted once, not a copy of it.

**Files of one megabyte or more.** Below it a copy gives back less than
reading it and every file of its length costs, and a system volume holds
millions of them. A number, not a setting.

**Found by length, then the first block, then the whole.** Files of
different lengths are not copies, and most lengths are held by one file. Of
the files that share a length, the first 64 KB are hashed; of those that
share that, the whole. The hash is BLAKE3 (the `blake3` crate): fast enough
that the disk is what a search waits on, and two different files never share
one. What was read is kept by path, length and write time, so a tree that
changed is searched again by reading only what changed. A search runs in the
background when the reader opens the page, says how far it is, and stops
when asked; what it read is kept, and a search begun again reads on from
there.

**The file kept** is the one with the most names - it is shared already,
and linking the rest to it changes nothing about it - then the oldest, then
the first a scan reaches (`Tree::scan_order`). The reader can keep another.
A file that has other names is kept, never linked: replacing one of its
names leaves its bytes under the others and gives nothing back.

**Linking is checked at the moment it happens.** The copy and the file kept
are compared byte for byte, each opened so that nobody can write to it while
they are (`FILE_SHARE_READ` only), with nothing past the length either. Only
then is a second name of the kept file made beside the copy and renamed over
it. The copy's path is never missing; a failure at any step - another
program has it open, the kept file has as many names as the volume allows,
the bytes are no longer the same - leaves the copy as it was and says why.
Both names are read again at once, so the tree counts the file once, as a
fresh scan would. A volume that has one name per file (FAT, exFAT) lists its
copies and links none.

**The price is said wherever linking is offered:** on the page, and again in
the question before anything is linked. Link what nobody edits - photos,
videos, music, archives.

## Consequences

Positive:

- Copies give their space back without a single path breaking: the program,
  the script and the habit that opened the copy open the same bytes.
- A false "these are the same" is impossible to act on: the hash says which
  files to compare, and the comparison itself is what decides.
- The record of what was linked is the file system itself: both names report
  two links, and midda marks the second name as it marks every hard link.
  There is no log beside it to go stale when either name is edited or
  deleted.

Negative:

- Two linked names stay one file. An editor that writes in place changes
  both; one that saves to a new file and renames it over the old one gives
  that name its own bytes again, silently, and the space is taken twice.
- The copy's own dates, attributes and alternate data streams are the kept
  file's from then on - the mark of a downloaded file among them.
- A search of a large folder reads every file that shares its length with
  another, once: minutes on a slow disk the first time.
- A program's file is a program's wherever it is: the places file gives
  every `.exe`, `.dll` and `.msi` to programs, so an installer downloaded
  twice is not offered - seen in the live run, and left so: a rule that
  made an exception for Downloads would be a second answer to whose a file
  is.

Rejected alternatives:

- **Delete all but one.** Frees the same space and breaks whatever opened
  the copy deleted; midda cannot say which one that is.
- **A choice between linking and deleting.** A setting where one way serves:
  deleting a known-unused copy needs no help from midda.
- **Block cloning or deduplication of the volume.** ReFS block clones and
  Windows Server's Data Deduplication keep copies apart on write, which is
  the better answer where it exists; neither is on the NTFS volume of a
  Windows desktop.
- **A hash alone, without the comparison.** BLAKE3 does not collide, but a
  file can change between the search and the link; the comparison is what
  makes the link safe at the moment it is made.
- **Files of every size.** Millions of small files read for a few megabytes
  back; one megabyte is where a copy starts to matter.

## Measured

In temporary folders only: a copy linked reads as it did, reports two links
and the kept file's identity, and nothing is left beside it; a copy that
differs in its last byte only is not linked and keeps its bytes; a read-only
copy is linked; a copy opened by another program with no sharing is left as
it was, with the program named as the reason. Linked, a folder of three files
of one megabyte - two the same - counts two megabytes, as a fresh scan of it
does.
