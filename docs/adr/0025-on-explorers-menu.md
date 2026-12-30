# 0025 — On Explorer's menu, and as it was left

Date: 2026-12-30
Status: accepted

## Context

A person looks at a folder in Explorer, wonders what fills it, and to ask midda
has to start it and find the folder again. And midda started from the beginning
each time: the size shown, the folder open, the place of the window.

## Decision

**A verb in the registry, not an extension.** *Analyze in midda* is three keys
under this account's `Software\Classes`: a folder, a drive, the empty space of
an open folder. They need no administrator, and nothing of midda's is loaded
into Explorer. Windows 11 shows such entries under *Show more options*; its
short menu takes them only from a signed package, which midda is not yet. The
window says so once the entry is on.

**The reader puts it there.** midda is a folder somebody unpacked. A program
that writes itself into a menu when it is first opened to be looked at is not
one to trust with a disk. One checkbox on the first screen puts it on and takes
it off, and reads the registry rather than a setting of its own, so it says what
is true.

**An entry that points at nothing is mended.** The next version is unpacked
beside this one and this one is deleted; the entry would then start nothing. A
window that opens and finds the program of the entry gone points it at itself.
One that starts another midda which is there is left: the reader has two and
chose that one.

**An elevated window has a WebView folder of its own.** Two WebViews at
different elevation cannot share one (ADR 0006), and the menu makes it ordinary
to have an accelerated window open and ask for a second one.

**What the window remembers is a file of midda's**, `window.json`: the size
shown. Not the WebView's storage, of which there are now two. The folder opened
last is not remembered but known, from the pictures already saved of each. It is
offered on the first screen as a line, not opened: midda started from its icon
may be wanted for anything, and a scan nobody asked for is a disk made busy.

## Alternatives considered

- **A crate shared with nitid**, which has a folder menu too. The two have three
  registry writes in common; nitid's part is mostly about file types and which
  program opens them. A crate would be larger than what it replaces.
- **Opening the last folder at once.** Fast where its index is fresh, and wrong
  every time the reader came for another disk.

## Consequences

- Deleting midda's folder leaves the entry behind until it is taken off or
  another midda mends it. An installer (planned) takes it off itself.
- An argument of `"C:\"` arrives as `C:"`, since the backslash escapes the
  quote; a drive clicked in Explorer comes exactly so, and is read back.
