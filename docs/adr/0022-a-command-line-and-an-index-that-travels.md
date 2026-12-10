# 0022 — A command line, and an index that travels

Date: 2026-12-10
Status: accepted

## Context

Everything midda knows was behind a window. A build server that runs out of
space has nobody in front of it; a scheduled task cannot press a button; and
the disk somebody asks about is often not the one the person answering has -
a colleague's laptop, a server, the machine in a bug report.

Two things were asked for: a command line for scripts, and a way to carry a
picture of a disk from one computer to another in one file.

Both are dangerous in the same way. The window deletes only what a person has
picked, with the list in front of them (ADR 0018). A script picks by rule and
nobody looks. And a picture of another computer names paths: its
`C:\Users\ada\app\node_modules` can exist on this computer too, and be
somebody's only copy.

## Decision

**One more door, not one more midda.** `midda` is a crate of its own
(`crates/midda-cli`) that holds arguments, printing and the question, and
nothing about disks. What the window did with a finding - ask the files their
checks need, say what it is, work out what goes, take it, write it down -
moved from the window's crate to the core (`findings`), and both doors call
it. Where midda keeps its log and the reader's rules is the core's to say too
(`home`): a deletion made from a script is in the log the window shows, and
what was kept in the window is kept from a script.

**Nobody to ask means nothing is deleted.** `midda clean` lists and asks. When
no one can answer, it deletes only with `--yes`; `--dry-run` deletes nothing,
and the two cannot be given together. Without `--rules` it takes only what
comes back as it was. What may not come back has to be named by its rule, and
goes to the Recycle Bin, or stays when the bin will not take it; `--for-good`
is the second question of the window, as a word.

**A rules file that does not read stops a cleaning.** In the window it costs
only itself, since a person sees the list. Here it might be the file that
keeps something, and there is no one to notice that it no longer does.

**The folder is made whole first.** A keep names a path from its drive, and a
script says `..`, a junction, a `subst` drive or a short name. The path is
followed to the folder it leads to before anything is matched against it. A
bare `D:` is the drive: Windows reads it as the folder a shell was last in on
D:, which is nobody's meaning when the question is what fills D:.

**The file is the index.** `midda scan --out disk.midx` writes the format an
index is saved in and a snapshot is kept in, with nothing added. There was one
format to freeze before 1.0, and there still is. JSON is for reading, with
`--json`; it is not a way back in.

**A picture is looked at and nothing more.** The window knows that what it has
open came from a file, and every path from the tree to the disk goes through
one function that refuses when it did: nothing is deleted, compressed, linked,
kept, searched for copies, cleaned by a tool or compared with this computer's
snapshots. The refusal is in the core's door, not in which buttons are drawn,
though the buttons are not drawn either. No keeper runs, so a picture is never
brought "up to date" with the wrong disk or saved over this computer's index
of the same path.

**A picture asks nothing of this computer.** Not the volume how it spells the
root, how full it is, or whether it has a bin: the root in a file somebody
sent may be a share, and opening a file is no reason to connect to one. The
checks that read files are not run; the entries they would have settled are
counted and said. Ages are measured to the moment the picture was written.

**JSON in ASCII.** Every character past ASCII is written as `\uXXXX`. Windows
PowerShell and `cmd` read a program's output in the console's code page, where
UTF-8 arrives as something else - and a script that then opens the path finds
nothing.

## Consequences

Positive:

- Scripts, CI and the task scheduler get the window's own answers, and the
  window shows what they did.
- A disk can be asked about from another computer with one file and no
  access, and a report of a wrong figure can carry the tree it is wrong about.
- The export and the MCP door (v0.20) have the report and the findings to
  call, in the core, with their names held by a test.

Negative:

- The file holds the name of everything under the folder. Names say a lot, and
  the command and the documentation say so; midda does not hide any.
- Its format may change before 1.0, and a picture from another version is then
  refused rather than read.
- Two programs in the archive, each with the core inside.

Rejected alternatives:

- **The window's program with arguments.** A windowed program on Windows has
  no console: its output goes nowhere a script can read without tricks, and a
  build server would carry a WebView to delete a folder.
- **A JSON index that the window opens.** A second format to keep in step, ten
  times the size, for a file nobody reads by hand at three million entries.
- **`--yes` implied where there is no terminal**, as some tools do. The one
  place nobody can object is the one place to be sure they were asked.
- **Deleting through a picture when the root is the same folder.** It may be:
  the same path, the same volume serial, even. It is also as old as the file.
  Scanning again takes a minute and is about what is there.

## Measured

On synthetic folders, 2026-12-10: a folder scanned, written and read back gives
the same document, with the folder gone. A name in Cyrillic
goes from the JSON through PowerShell's pipeline and opens. Ctrl+Break in the
middle of deleting 22,500 files stopped after 499, exited with 1, and the log
has the entry with what went. Opened as a picture of a folder
that was there, the window listed what could go and refused, command by
command, to touch it.
