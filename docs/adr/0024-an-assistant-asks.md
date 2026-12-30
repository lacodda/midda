# 0024 — An assistant asks

Date: 2026-12-30
Status: accepted

## Context

"Why is my disk full" is asked of an assistant as often as of a program, and an
assistant with a shell answers it by listing folders for minutes and guessing
what is safe. midda knows: which rule found a folder, what brings it back, what
grew since last week. ADR 0022 gave that to scripts, one command at a time, each
reading the disk from the start.

## Decision

**`midda mcp` serves the Model Context Protocol over standard input and output**,
on the line's own crate (`lacodda-mcp`), which holds arguments to their schema and
survives a tool that fails. Five tools: `disks`, `overview`, `folder`,
`could_go`, `grew`.

**It only looks.** There is no tool that deletes, compresses, links or empties,
and no option that turns one on. What an assistant is told - a web page, a
file's name - can be written by somebody else, and ADR 0018 is that nothing is
deleted without asking the person. The instructions say to leave deleting to
them, and how: the window and `midda clean` ask, and send to the Recycle Bin what
may not come back.

**An answer comes from a picture, and says how old it is.** Reading a system
volume without administrator rights takes a minute or two, and a conversation asks
ten questions. The freshest picture that has the folder in it answers - the one
the window saved, or one read for an earlier question - and `read_again` reads
the disk. Two are held in memory at a time.

**What it reads is not saved.** "Since last time", in the window, is since the
window last had the folder open. An assistant asked in between would move that
moment without anybody seeing it.

**The answers are Markdown, not the documents of `--json`.** A program that wants
a document has the command line. Who reads these is a language model: a size in
words is repeated right where one in bytes is rounded wrong, a date in words needs
no arithmetic, and the text is a third as long.

**Of a finding in a picture, the file is asked whether it is still there.** A
picture may be a week old, and what was deleted since is not offered again. Its
size is the picture's.

## Consequences

Positive:

- One question to the assistant instead of a scan and a screenshot.
- The figures are the window's: the same picture, the same rules, the reader's
  own among them.

Negative:

- The first question about a folder with no picture waits for the disk to be read,
  and the protocol crate reports no progress. A client with a short patience may
  give up on the answer; the read goes on, and the next question has it.
- The names of the folders and files listed go where the assistant runs. The
  documentation says so.

Rejected alternatives:

- **A tool that deletes, behind a confirmation the client shows.** Clients differ
  in whether they show one, and people allow a tool once for good.
- **`copies` as a tool.** Finding copies reads files whole, for as long as the
  disk takes, and brings back every one kept in a cloud. It is a command to be
  started knowingly.
- **Bringing the window's picture up to date from the change journal.** The journal
  needs administrator rights, which a server beside an editor does not have.
