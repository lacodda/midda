# 0023 — A picture in four files

Date: 2026-12-30
Status: accepted

## Context

What midda knows of a disk left it in two ways: an index for another midda
(ADR 0022), and JSON on standard output for a program. A person who wants a
table to sort, or a text to paste into a chat and ask about, had neither -
and in the window there was no way out at all but a screenshot.

## Decision

**The name of the file says what is in it.** `midda scan --out` takes a
`.midx`, a `.csv`, a `.json` or a `.md`, and can be given more than once, so
one read of a disk gives all of them. The window's **Save as a file…** offers
the same four and calls the same function (`export`). A name that says none of
them is refused before anything is read. ADR 0022 refused `--out disk.json`,
because what would have been in it was an index; now it is JSON, and the
document is the one `--json` prints.

**Only the index is a way back in.** The other three are of a report, cut to
the largest entries. What was cut is a line of its own in each - `rest` in the
table, *n more* in the text - so a level adds up to the entry above it, and none
of them passes for the whole disk.

**What is searched lists more than what is read.** A table and a JSON file have
100 entries of each folder and three levels; a screen and a text have 20 and
one. A text of three levels was tried, and was forty lines of the packages in
one `node_modules`. `--top` and `--depth` change them all.

**The table is for a spreadsheet, not for a program.** It starts with the mark
Excel needs to read UTF-8, ends its lines as RFC 4180 says, and writes times as
a spreadsheet reads them, in UTC. A program has JSON. It has a `depth` column,
because a folder's line counts what is in it and a sum down the whole column
would count everything several times over.

**No column of bare names.** A spreadsheet runs a value that starts with `=`,
and a file can be called that. A path starts with a drive or a share. Every
other value is a number or a word of midda's own.

**Markdown on standard output too.** `--markdown` prints the text that `.md`
holds: the paragraph, who holds what, the largest entries. It is what the window
copies, with the list under it.

## Consequences

Positive:

- One place writes each form, and both doors have all four.
- A picture sent by somebody can be turned into a table without the disk it is
  of: `midda scan disk.midx --out disk.csv`.

Negative:

- Excel in a language whose decimal sign is a comma expects semicolons in a
  `.csv`, and puts a line in one cell when it is opened by a double click.
  Importing it (Data, From Text/CSV) reads it right, and the documentation says
  so. A semicolon would break it for everybody else.
- Four names to keep in step between the core and the window's save dialog.

Rejected alternatives:

- **`--csv` and `--md` on standard output as well as `--json`.** A table that
  goes through PowerShell's pipe is read in the console's code page and written
  back in another; the names in it do not survive. A file midda writes itself
  is what it says.
- **Every entry in the table.** A spreadsheet stops at 1,048,576 rows, and a
  system disk has three times that. Whoever needs every entry has the index.
- **`sep=,` as the first line**, which makes Excel read commas in any language:
  it is not CSV to anything else, and Excel then ignores the mark that says
  UTF-8.
