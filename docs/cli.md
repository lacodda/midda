# The command line

`midda.exe` is the same midda without a window: the same scan, the same rules,
the same log of what was deleted. It is for a script, a build server, the task
scheduler - and for a computer whose disk you want to look at from another one.

It is in the release archive beside `midda-desktop.exe`. Nothing is installed;
put the folder in `PATH` to type `midda` anywhere.

```console
> midda scan D:
> midda scan D: --json
> midda clean C:\Projects --rules node_modules --dry-run
> midda copies C:\Users\ada
> midda mcp
```

Every command prints for a person, and with `--json` one JSON document for a
program. The answer goes to standard output; what is said beside it - a counter,
a warning - to standard error, so a pipe carries the answer alone.

| Exit status | |
| --- | --- |
| 0 | Done as asked. Nothing to clean is done, too. |
| 1 | Done in part: an entry stayed, it was stopped, or the log could not be written. |
| 2 | Not done: the folder cannot be read, a rule is not known, nobody was there to ask. |

Administrator rights are never needed. With them - in a terminal started as an
administrator - an NTFS volume is read from its Master File Table, in seconds
rather than minutes, and gives the same figures.

## `midda scan`

What occupies a folder: how much, what it is for, and its largest entries.

```console
midda scan [PATH] [--json | --markdown] [--out FILE]... [--top N] [--depth N]
```

`PATH` is a folder, a drive - `D:` is the whole drive, whatever folder you were
last in on it - or an index written with `--out`. Without it, the folder you are
in.

| Option | |
| --- | --- |
| `--top N` | How many entries of each folder to list, the largest first: 20 unless said, and 100 in a `.csv` or `.json` file. What is past them is one line, so a level always adds up. |
| `--depth N` | How many levels down to list: 1 unless said, and 3 in a `.csv` or `.json` file. |
| `--json` | One JSON document, below. |
| `--markdown` | A text to paste into a chat or a note: why it is as full as it is, who holds what, and the largest entries. |
| `--out FILE` | Also write it to a file, as [the name of the file says](#a-disk-in-a-file). Can be given more than once. |

The document:

| Key | |
| --- | --- |
| `at`, `readAt` | The moment the picture is of, and when the folder was last read in full. Times are milliseconds since the Unix epoch. |
| `scannedBy`, `tookMs`, `fallback` | `mft` or `walk`, how long it took, and why the slower one was used when the faster failed. |
| `space` | `total` and `free` of the volume, when `PATH` is a whole one. |
| `story` | Why it is as full as it is, in a paragraph. |
| `consumers` | Who the bytes are for - `windows`, `development`, `media` and the rest - each with `size` and what of it can go, `frees`. |
| `root` | The folder: `name`, `path`, `kind`, `size`, `entries`, `modified`, `accessed`, `traits`, `names`, its largest `children`, and the rest of them added up in `more`. |
| `skipped` | What could not be read, each with `path` and `reason`. It is in no total. |
| `clusterBytes`, `sharedNames`, `sharedBytes` | The cluster size, and what hard links would have counted twice. |

Every `size` is two numbers: `allocated`, what the volume gives back when it
goes, and `logical`, what it reads as. An entry deeper than `--depth` has no
`children` key; an empty folder has an empty one.

The document is plain ASCII, with everything else as `\uXXXX`: PowerShell and
`cmd` read a program's output in the console's code page, and a name in any
other alphabet would not arrive as itself.

```powershell
# The three largest folders in Projects, in gigabytes
$scan = midda scan C:\Projects --top 3 --json | ConvertFrom-Json
$scan.root.children | Select-Object name, @{ n = 'GB'; e = { [math]::Round($_.size.allocated / 1GB, 1) } }
```

## `midda clean`

Deletes what [the rules](rules.md) find - midda's own and yours - the way the
window does. It lists what would go, and asks.

```console
midda clean [PATH] [--rules RULE,RULE] [--older-than DAYS] [--dry-run | --yes] [--for-good] [--json]
```

| Option | |
| --- | --- |
| `--rules RULE,RULE` | Only what these rules find, by id (`node-modules`) or by name (`node_modules`). Without it, everything that comes back as it was. What may not come back goes only when its rule is named. |
| `--older-than DAYS` | Only what nothing has written to for this many days. |
| `--dry-run` | Say what would go, and delete nothing. |
| `--yes` | Delete without asking. |
| `--for-good` | Delete for good what may not come back, too, instead of moving it to the Recycle Bin. |
| `--json` | One JSON document, below. Needs `--dry-run` or `--yes`. |

How each entry goes is the window's rule. What comes back as it was - a
`node_modules` with its lockfile beside it, a `target` - is deleted for good,
since the Recycle Bin would only move it. What may not come back goes to the bin,
and is never deleted instead when the bin will not take it: it stays, and is
listed with why. `--for-good` is how you say otherwise.

Some things it will not do:

- **Delete because nobody was there to say no.** In a script, with nobody at a
  terminal, it deletes only with `--yes`.
- **Pass over something you keep.** What you kept in the window is kept here. If
  one of your rules files does not read, nothing is deleted until it does: it may
  be the one that keeps something.
- **Delete from a picture.** `PATH` is a folder on this computer, never an index.

Every deletion is measured by reading the folder again, and written in the log
the window shows, with the command that brings it back and the folder to run it
in. Ctrl+C stops after the file in hand and says what was done; a second one does
not wait.

The document:

| Key | |
| --- | --- |
| `root`, `dryRun` | The folder, and whether only looking was asked for. |
| `entries` | What goes or went: `path`, `rule`, `name`, `group`, `risk` (`safe` or `caution`), `way` (`for-good` or `recycle-bin`), `holds`, `frees`, `command` and `explain` for how it comes back - and `done`, with what was `removed` and what it held `before` and `after`. `done` is `null` for what was not tried. |
| `heldBack` | What was asked for and does not go, with `why`. |
| `frees`, `bins` | What deleting the entries gives back at once, and once the bin is emptied. |
| `freed`, `binned` | What was measured to have gone. |
| `stopped`, `unlogged` | Whether it was stopped, and why the log could not be written. |

### On a schedule

Each Monday, the dependencies and builds of projects nobody has touched for a
month:

```powershell
schtasks /Create /SC WEEKLY /D MON /ST 09:00 /TN "midda" /TR "C:\Tools\midda\midda.exe clean C:\Projects --rules node-modules,cargo-target --older-than 30 --yes"
```

Run it once with `--dry-run` first, and read the list.

## `midda copies`

Your files that hold the same bytes, a megabyte or more each: what the window
lists under **Duplicates**.

```console
midda copies [PATH] [--top N] [--json]
```

| Option | |
| --- | --- |
| `--top N` | How many sets of copies to list, those that would give most back first. 20 unless said. |
| `--json` | One JSON document, below. |

Files of one length are read, first their first block and then whole, so it takes
as long as the disk takes to read them. Ctrl+C stops it. Windows' files and
programs' are not looked at, nor what a rule finds whole: a copy inside a
`node_modules` goes with it.

It looks, and changes nothing. A copy is made a second name of the file kept in
the window, which asks which one that is.

The document:

| Key | |
| --- | --- |
| `root`, `smallest` | The folder, and the shortest file looked at, in bytes. |
| `sets` | Each set: `digest`, the BLAKE3 hash of what the files hold; `holds`, what the copies take; `frees`, what linking them gives back; and `files` with `path`, `size`, `modified`, `names` and `kept`, which is true of the one midda would keep. |
| `more` | The sets past those listed: `count` and `frees`. |
| `count`, `copies`, `holds`, `frees` | All of them, listed or not: how many sets, how many copies beside the files kept, what the copies take, and what linking gives back. |
| `refused` | Why the volume cannot give a file a second name, when it cannot. Then `frees` is zero. |
| `unread` | The files that could not be read, each with `path` and `why`. |

A copy with more than one of its `names` gives nothing back: its bytes stay under
the others.

```powershell
# Every copy that is not the one kept
(midda copies C:\Users\ada --top 1000 --json | ConvertFrom-Json).sets.files | Where-Object { -not $_.kept } | Select-Object path
```

## `midda mcp`

A server for an assistant that speaks the [Model Context
Protocol](https://modelcontextprotocol.io): the assistant's program starts it and
asks over standard input and output. In Claude Code:

```console
claude mcp add midda -- midda mcp
```

In a program that keeps its servers in a JSON file:

```json
{ "mcpServers": { "midda": { "command": "midda", "args": ["mcp"] } } }
```

Then ask it why the disk is full, what of it could go, what grew this week.

| Tool | |
| --- | --- |
| `disks` | The drives and how full each is, and the folders midda has a picture of. |
| `overview` | Why a drive or folder is as full as it is, and its largest entries. |
| `folder` | The largest entries of any folder, up to six levels down. |
| `could_go` | What the rules find that can be deleted, and how it comes back. `older_than_days` leaves out what was written to lately. |
| `grew` | What grew and what was freed since an earlier picture, and at what pace. `days` picks the picture. |

An answer comes from the freshest picture there is: the one the window saved when
it last had the folder open, or one read for an earlier question. It begins with
how old that is, and `read_again` has the disk read instead.

**It only looks.** No tool deletes, moves or changes a file, and nothing it reads
is saved. The assistant is told to leave deleting to you: the window and `midda
clean` ask first, and keep a log.

What it answers goes to the assistant, and with it wherever the assistant runs:
the names of folders and files, their sizes and dates, and of what could go the
line the window shows of it - where a shortcut leads, what program an installer
is of, the remote of a repository, without the password if its address has one.
Never what is in a file of yours.

## A disk in a file

`--out` writes a file, and its name says what goes in it:

| Name | |
| --- | --- |
| `disk.midx` | The whole picture - every entry, not only the ones listed. The one midda opens again. |
| `disk.csv` | The entries listed, as a table for a spreadsheet. |
| `disk.md` | What `--markdown` prints. |
| `disk.json` | What `--json` prints, and more of it. |

One read of a disk can give several:

```console
> midda scan D: --out server.midx --out server.csv
```

The window writes the same four: **Snapshots**, then **Save as a file…**.

### The table

A line for the folder, then its largest entries, each followed by what is in it,
100 of each folder and three levels unless `--top` and `--depth` say otherwise.

| Column | |
| --- | --- |
| `depth` | 0 for the folder, 1 for what is in it, and so on. A folder's line counts everything in it, so pick one depth before adding a column up. |
| `path` | Where it is. |
| `kind` | `directory`, `file`, or `rest`: what the folder at `path` has past the entries listed, added up. |
| `allocated`, `logical` | On disk and by size, in bytes. |
| `entries` | How many entries it is, itself included; for `rest`, how many of the folder's own. |
| `modified_utc`, `accessed_utc` | When anything in it was last written, and when a file in it was last opened where the volume keeps that. |

In Excel, bring it in with **Data > From Text/CSV**. Where the decimal sign is a
comma, a double click puts each line in one cell: Excel expects semicolons there.

### The whole picture

Open it on another computer: in midda's window with **Open an index…**, by
dropping the file on `midda-desktop.exe`, or with `midda scan server.midx`. The
window shows what it shows of a disk - the tree and the picture, what fills it,
what is untouched, what could go - as of the moment the file was written.

It is for looking. Nothing is deleted, compressed, linked or kept through a
picture, and nothing at its paths is opened: `C:\Users\ada` in it is another
computer's, and the one here is somebody else's. What only the files could say -
whether a shortcut leads anywhere, whether a working copy is on its remote - is
counted, not guessed.

A `.midx` holds **the name, size and dates of everything under the folder**, and
the contents of nothing. Names say a lot: read it as you would a directory
listing before you send it - and the other three the same way: they name the
entries they list. It takes some 45 bytes an entry, and zips well, which
an issue tracker that takes only known kinds of files will want anyway.

It is written in the format midda saves its own index in, which may change
before 1.0: a file from another version may be refused, and says so.
