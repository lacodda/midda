/**
 * The door to midda-core. Every shape the window receives is declared here, and
 * every call goes through here — a component that reached for `invoke` directly
 * would be a second place that knows what a byte means.
 */

import { invoke } from '@tauri-apps/api/core'

/** Which of the two sizes the window is showing. */
export type SizeBasis = 'allocated' | 'logical'

/** What a column is ordered by. Mirrors `SortKey` in midda-core. `growth`
 * is known only in a comparison; in any other tree every row is unknown. */
export type SortKey = 'allocated' | 'logical' | 'name' | 'modified' | 'entries' | 'growth'

/** Which way a column points. Mirrors `Direction`. */
export type Direction = 'ascending' | 'descending'

/** A column and the way it points. Mirrors `Sort`. */
export interface Sort {
  key: SortKey
  direction: Direction
}

/** The slice of an ordered list the window is drawing. Mirrors `Span`. */
export interface Span {
  offset: number
  limit: number
}

/**
 * Why an entry's two sizes differ. Mirrors `Traits` in midda-core.
 *
 * Bits rather than an enum, because a file can be several of these at once: a
 * cloud placeholder is sparse as well, and a sparse file can have a second
 * name. The values are the core's and must not be reordered — they cross the
 * bridge as a number.
 */
export const TRAIT = {
  /** The bytes live in the cloud; the file is a stub until something opens it. */
  placeholder: 1 << 0,
  /** NTFS is storing the contents compressed. */
  compressed: 1 << 1,
  /** The file has holes: ranges that read as zeroes and occupy nothing. */
  sparse: 1 << 2,
  /** The same bytes are reachable under another name on this volume. */
  linked: 1 << 3,
  /** This is the name those shared bytes were counted under. */
  countedHere: 1 << 4,
  /** Somewhere beneath this directory is a name for bytes counted elsewhere. */
  holdsShared: 1 << 5,
} as const

/** Whether `traits` carries `trait`. */
export function hasTrait(traits: number, bit: number): boolean {
  return (traits & bit) === bit
}

/**
 * Whether this entry is a second name for bytes counted elsewhere.
 *
 * The row that shows zero is the one wanting an explanation, not the row that
 * shows the bytes — so the polarity here is the whole point of the function.
 */
export function isSharedName(traits: number): boolean {
  return hasTrait(traits, TRAIT.linked) && !hasTrait(traits, TRAIT.countedHere)
}

/** How a file came to be in the view of what changed. Mirrors `Change`. */
export type Change = 'created' | 'written'

/**
 * Which tree a question is about: the folder as it is, what was written in
 * it lately, two pictures of it compared, or the folder as it is by what of
 * it nothing has written to for a year (the same ids as `index`). Mirrors
 * `View` in src-tauri/src/session.rs.
 */
export type View = 'index' | 'changes' | 'compare' | 'old'

/** Both sizes of something. Mirrors `Size` in midda-core. */
export interface Size {
  logical: number
  allocated: number
}

/** How an entry came to be in a comparison. Mirrors `Mark`. */
export type Mark = 'new' | 'gone' | 'changed' | 'replaced'

/** What a row of a comparison carries: the other moment. Mirrors `ComparedRow`. */
export interface ComparedRow {
  /** What it held then; what it holds now is the row's own size. */
  before: Size
  /** How many bytes moved under it: grown and freed, added. */
  moved: Size
  mark: Mark
}

/** One row of the table. Mirrors `Row` in src-tauri/src/session.rs. */
export interface Row {
  id: number
  name: string
  /** The bytes the volume gives up if this goes away. midda's default. */
  allocated: number
  /** The bytes a reader would get out of it. */
  logical: number
  isDirectory: boolean
  entries: number
  /** Milliseconds since the Unix epoch, or `null` when the filesystem would not say. */
  subtreeModified: number | null
  path: string
  /** Why the two sizes differ, as the bits of `TRAIT`. */
  traits: number
  /** How many names these bytes have, or `null` when it could not be asked. */
  links: number | null
  /** In the view of what changed, whether the file is new or was written to. */
  change: Change | null
  /** In a comparison, what it held then and how much moved under it. */
  compared: ComparedRow | null
  /** In the view of what is untouched, what of it nothing has written to for a year. */
  untouched: Size | null
  /** When a file beneath this was last opened, where the volume keeps that. */
  accessed: number | null
}

/** One page of an ordered list. Mirrors `Page`. */
export interface Page {
  rows: Row[]
  /** Where these rows start in the whole list. */
  offset: number
  /** How many rows the list holds, drawn or not. */
  total: number
}

/** The way down to one entry, and the ids it was given in. Mirrors `Trail`. */
export interface Trail {
  arena: number
  rows: Row[]
}

/** A picture on screen. Mirrors `ScanResult`. */
export interface ScanResult {
  root: Row
  clusterBytes: number | null
  skipped: number
  /** How many entries were second names for bytes counted elsewhere. */
  sharedNames: number
  /** The bytes those second names would have been counted as, and are not. */
  sharedReclaimed: number
  /** Which scanner read this: `walk` or `mft`. */
  scannedBy: string
  /** Why the MFT reader gave way to the walk, when it did. */
  fallback: string | null
  /** How long the last full read took; zero for an index read back from disk. */
  elapsedMs: number
  /** When the folder was last read in full, as milliseconds since the epoch. */
  readAt: number | null
  /** Whether the volume keeps the time files were last opened. */
  accessKept: boolean
  /** The file this was read from, when it is a picture of a disk - another
   * computer's, perhaps - and not a folder of this one: it is looked at, and
   * the core refuses to do anything more through it. */
  picture: Picture | null
}

/** The file a picture was read from. Mirrors `PictureRow`. */
export interface Picture {
  file: string
  /** When it was written: the moment the picture is of. */
  at: number | null
}

/** How the picture on screen is kept current. `picture` is one read from a
 * file: nothing keeps it, and nothing could. Mirrors `Mode`. */
export type Mode = 'none' | 'journal' | 'watching' | 'still' | 'picture'

/** What the window says about how current its picture is. Mirrors `Freshness`. */
export interface Freshness {
  mode: Mode
  /** The picture is the index saved at this moment, not yet brought up to date. */
  savedAt: number | null
  /** The change journal is being read from where the saved index left off. */
  catchingUp: boolean
  /** Why the picture is as current as it is, when that needs saying. */
  note: string | null
}

/** The open folder from outside. Mirrors `SessionState`. */
export interface SessionState {
  /** A full read is running — the first, or one under the picture on screen. */
  reading: boolean
  entries: number
  bytes: number
  /** MFT records read so far; zero on the walk. */
  records: number
  result: ScanResult | null
  error: string | null
  freshness: Freshness
  /** When a change was last applied. */
  appliedAt: number | null
  /** Moves with every change to what is on screen. */
  version: number
  /** Moves when the tree was read anew and every id held before means something else. */
  arena: number
  /** A compression running now, and how far it is. */
  compressing: CompressingRow | null
  /** A deletion running now, and how far it is. */
  deleting: DeletingRow | null
  /** A search for copies running now, and how far it is. */
  searching: SearchingRow | null
  /** Copies being linked now, and how far it is. */
  linking: LinkingRow | null
}

/** How far a search for copies is. Mirrors `SearchingRow`. */
export interface SearchingRow {
  /** Files read, whole or their first block, and the bytes read. */
  files: number
  bytes: number
  /** What there is to read, as far as is known: it grows once the first
   * blocks say which files to read whole. */
  of: number
}

/** How far linking copies is. Mirrors `LinkingRow`. */
export interface LinkingRow {
  /** The copy in hand. */
  path: string
  items: number
  done: number
  /** Bytes compared so far, and what the copies read as. */
  bytes: number
  of: number
}

/** How far a deletion is. Mirrors `DeletingRow`. */
export interface DeletingRow {
  /** The entry in hand. */
  path: string
  /** Entries picked, and done. */
  items: number
  done: number
  /** Files gone through so far, and what they read as - and what the whole
   * reads as. */
  files: number
  bytes: number
  of: number
}

/** How far a compression is. Mirrors `CompressingRow`. */
export interface CompressingRow {
  path: string
  /** Files gone through so far, and what they read as. */
  files: number
  bytes: number
  /** What the whole reads as. */
  of: number
}

/** What was written lately. Mirrors `ChangesSummary`. */
export interface ChangesSummary {
  root: Row
  arena: number
  created: number
  written: number
  deleted: number
  since: number | null
  /** The oldest change the journal holds. */
  reachesBackTo: number | null
  /** Whether the journal covers the whole span asked about. */
  covers: boolean
}

/** A picture of the folder kept for later. Mirrors `Kind` in midda-core's
 * snapshot module: the folder as it was last closed, or one the reader took. */
export type SnapshotKind = 'last' | 'taken'

/** One snapshot of the open folder. Mirrors `SnapshotRow`. */
export interface SnapshotRow {
  /** Its file name, which is what it is asked for by. */
  name: string
  kind: SnapshotKind
  /** The moment it is a picture of. */
  at: number | null
  /** What it takes on disk. */
  bytes: number
  /** Why it cannot be compared, when it cannot. */
  unusable: string | null
}

/** The snapshots of the open folder. Mirrors `Snapshots`. */
export interface Snapshots {
  snapshots: SnapshotRow[]
  bytes: number
  /** Why there is no picture of last time from this opening, when it matters. */
  lastNote: string | null
  /** Why nothing can be taken or compared with now yet, when it cannot. */
  notNow: string | null
}

/** What a comparison adds up to. Mirrors `Totals`. */
export interface Totals {
  before: Size
  now: Size
  /** Everything written in between and still there. */
  grown: Size
  /** Everything that went in between: after a cleanup, what came back. */
  freed: Size
  new: number
  gone: number
  changed: number
}

/** A comparison on screen. Mirrors `ComparisonSummary`. */
export interface ComparisonSummary {
  root: Row
  arena: number
  /** The earlier moment. */
  then: number | null
  /** The later one. */
  now: number | null
  /** Whether the later picture is the folder as it is, not a snapshot. */
  toNow: boolean
  totals: Totals
}

/** What kind of place a report line is. Mirrors `PlaceKind`. */
export type PlaceKind = 'gone' | 'new' | 'replaced' | 'files'

/** One place in a report. Mirrors `PlaceRow`. */
export interface PlaceRow {
  id: number
  path: string
  isDirectory: boolean
  kind: PlaceKind
  freed: Size
  grown: Size
  entries: number
}

/** The places past the ones listed, added up. Mirrors `Rest`. */
export interface Rest {
  places: number
  bytes: number
}

/** The report of a comparison. Mirrors `Report`. */
export interface Report {
  arena: number
  freed: PlaceRow[]
  freedRest: Rest
  grown: PlaceRow[]
  grownRest: Rest
}

/** One line of who is eating the disk. Mirrors `GrowerRow`. */
export interface GrowerRow {
  /** The folder in the view's tree. */
  id: number
  path: string
  /** What the whole folder grew by, the lines inside it included; in the
   * list of what was freed, what it freed. */
  growth: number
  /** What this line accounts for apart from the lines inside it. */
  own: number
  /** How many lines are named inside it. */
  inside: number
  /** The files directly in the folder compared, not a folder. */
  loose: boolean
  /** How many entries came, went or changed under it. */
  entries: number
  /** In a comparison, how the folder came to be in it. */
  mark: Mark | null
}

/** One side of who is eating the disk. Mirrors `GrowerSide`. */
export interface GrowerSide {
  growers: GrowerRow[]
  /** The lines past the ones listed, added up. */
  more: Rest
  /** What grew in pieces too small to name, on balance. */
  rest: number
  /** What a folder had to account for on its own to be named. */
  threshold: number
}

/** How fast the folder grew. Mirrors `PaceRow`. */
export interface PaceRow {
  /** Growth in a day, on the size shown. */
  perDay: number
  /** Days until the volume's free space is gone at this pace, on disk. */
  fullInDays: number | null
}

/** Who is eating the disk. Mirrors `Top`. */
export interface Top {
  arena: number
  grew: GrowerSide
  /** What shrank, in a comparison; `null` in the view of what was written. */
  freed: GrowerSide | null
  spanMs: number | null
  /** `null` unless the view is a comparison a day or more long. */
  pace: PaceRow | null
  /** What the volume had free when the comparison was made. */
  free: number | null
}

/** A rectangle in fractions of the box being drawn. Mirrors `Rect`. */
export interface Rect {
  x: number
  y: number
  width: number
  height: number
}

/** How long nothing in a layer has been written, as a band. Mirrors `Stratum`
 * in midda-core, in the order `Stratum::ALL` lists them: the youngest first. */
export type Stratum = 'month' | 'half-year' | 'year' | 'two-years' | 'five-years' | 'older' | 'undated'

/** Whether a layer of this band is a fossil: untouched for a year or more.
 * Mirrors `Stratum::is_fossil`. */
export function isFossil(stratum: Stratum): boolean {
  return stratum === 'two-years' || stratum === 'five-years' || stratum === 'older'
}

/** What a tile is made of, as far as the colour is concerned. Mirrors `Category`. */
export type Category = 'build' | 'source' | 'media' | 'other'

/** What a tile held at two moments, on the basis drawn. Mirrors `Delta`. */
export interface Delta {
  before: number
  now: number
}

/** One rectangle of a laid-out treemap. Mirrors `Tile`. */
export interface Tile {
  /** The node, or `null` for the tile that gathers what was too small to draw. */
  id: number | null
  name: string
  /** The bytes this tile's area is proportional to. */
  bytes: number
  rect: Rect
  isDirectory: boolean
  category: Category
  entries: number
  /** The full path, for the tooltip. Empty for the gathered remainder, which
   * stands for many paths and so has none. */
  path: string
  /** In a comparison, what it held then and holds now; there the area is
   * how much moved, and this says which way. */
  change: Delta | null
  /** How long nothing in it has been written, as a band; `null` for the
   * gathered remainder and in a comparison. */
  stratum: Stratum | null
}

/** What the window asks the core to lay out. Mirrors `Layout`. */
export interface Layout {
  basis: SizeBasis
  /** How wide the box is relative to its height, so "square" means square on
   * screen rather than square in fraction space. */
  aspect: number
  /** The smallest fraction of the box a tile may take before it is gathered. */
  minArea: number
  maxTiles: number
}

/** A drive the user can point a scan at. Mirrors `Volume`. */
export interface Volume {
  path: string
  label: string
  total: number | null
  free: number | null
}

export function listVolumes(): Promise<Volume[]> {
  return invoke<Volume[]>('list_volumes')
}

/**
 * Where scans stand with the fast scanner. Mirrors `Acceleration` in
 * midda-core: `active` reads the MFT, `needs-elevation` could after a restart
 * as administrator, `unsupported` never can (not NTFS, not Windows).
 */
export type Acceleration = 'active' | 'needs-elevation' | 'unsupported'

/** Where `path` — or, with none, the system drive — stands with the fast scanner. */
export function acceleration(path: string | null): Promise<Acceleration> {
  return invoke<{ state: Acceleration }>('acceleration', { path }).then((answer) => answer.state)
}

/**
 * Restarts midda as an administrator, scanning `path`. Resolves only if the
 * restart failed to happen — on success this window closes — so a rejection
 * carries the reason to show.
 */
export function accelerate(path: string | null): Promise<void> {
  return invoke<void>('accelerate', { path })
}

/** What to open: a folder of this computer's, or a picture from a file.
 * Mirrors `Open` in src-tauri/src/elevate.rs. */
export interface LaunchRequest {
  kind: 'folder' | 'picture'
  path: string
}

/** What this window was started to open, once; `null` after that. */
export function launchRequest(): Promise<LaunchRequest | null> {
  return invoke<LaunchRequest | null>('launch_request')
}

/** Opens `path`: its saved index at once if there is one, then kept current. */
export function startScan(path: string): Promise<void> {
  return invoke<void>('start_scan', { path })
}

/** What the name of an index file ends in. Mirrors `EXTENSION` in
 * midda-core's fresh::store. */
export const PICTURE_EXTENSION = 'midx'

/** Opens the index in the file at `path`, written with `midda scan --out`
 * here or on another computer: a picture to look at. */
export function openPicture(path: string): Promise<void> {
  return invoke<void>('open_picture', { path })
}

export function scanProgress(): Promise<SessionState> {
  return invoke<SessionState>('scan_progress')
}

export function cancelScan(): Promise<void> {
  return invoke<void>('cancel_scan')
}

/** Reads the open folder again in full, keeping the picture until the new one is ready. */
export function rescan(): Promise<void> {
  return invoke<void>('rescan')
}

/**
 * Whether a refusal means the ids asked about are from a tree read before this
 * one, or name an entry since deleted. Not a failure to show: the window finds
 * its place again by path.
 */
export function isStale(cause: unknown): boolean {
  return cause === 'stale'
}

/** One page of the children of `id`. `basis` is what growth is read on, in
 * a comparison. */
export function listChildren(view: View, arena: number, id: number, sort: Sort, basis: SizeBasis, span: Span): Promise<Page> {
  return invoke<Page>('list_children', { view, arena, id, sort, basis, span })
}

export function trailTo(view: View, arena: number, id: number): Promise<Row[]> {
  return invoke<Row[]>('trail_to', { view, arena, id })
}

/** The way down to `path`, or to the deepest folder above it still there. */
export function trailToPath(view: View, path: string): Promise<Trail> {
  return invoke<Trail>('trail_to_path', { view, path })
}

export function treemap(view: View, arena: number, id: number, layout: Layout): Promise<Tile[]> {
  return invoke<Tile[]>('treemap', { view, arena, id, layout })
}

/** What was written in the last `hours`, from the change journal. */
export function changesSince(hours: number): Promise<ChangesSummary> {
  return invoke<ChangesSummary>('changes_since', { hours })
}

/** The snapshots of the open folder. */
export function listSnapshots(): Promise<Snapshots> {
  return invoke<Snapshots>('snapshots')
}

/** Takes a snapshot of the open folder as it is now. */
export function takeSnapshot(): Promise<SnapshotRow> {
  return invoke<SnapshotRow>('take_snapshot')
}

/** What the folder on screen can be written as, by what the name of the file
 * ends in, the whole picture first. Mirrors `Format` in midda-core's export. */
export const FILE_FORMS = [
  { name: 'Picture for midda', extensions: [PICTURE_EXTENSION] },
  { name: 'Table', extensions: ['csv'] },
  { name: 'Text', extensions: ['md'] },
  { name: 'JSON', extensions: ['json'] },
]

/** Writes the folder on screen to `file`, as its name says; what the file
 * takes, in bytes. */
export function saveAsFile(file: string): Promise<number> {
  return invoke<number>('save_as_file', { file })
}

/** What the window opens as it was left. Mirrors `Remembered` in the window's
 * core. */
export interface Remembered {
  settings: Settings
  /** The folder open last, unless it was a drive or is gone. */
  last: LastFolder | null
}

export interface Settings {
  basis: SizeBasis
}

export interface LastFolder {
  path: string
  /** When its picture was saved. */
  at: number | null
}

export function remembered(): Promise<Remembered> {
  return invoke<Remembered>('remembered')
}

export function remember(settings: Settings): Promise<void> {
  return invoke<void>('remember', { settings })
}

/** Whether "Analyze in midda" is on the menu Explorer opens over a folder. */
export function folderMenu(): Promise<boolean> {
  return invoke<boolean>('folder_menu')
}

/** Puts it there or takes it off; whether it is there now. */
export function setFolderMenu(on: boolean): Promise<boolean> {
  return invoke<boolean>('set_folder_menu', { on })
}

export function deleteSnapshot(name: string): Promise<void> {
  return invoke<void>('delete_snapshot', { name })
}

/** Compares the snapshot `from` with `to`, or with the folder as it is now
 * when `to` is `null`. Whichever is older is "then". */
export function compareSnapshots(from: string, to: string | null): Promise<ComparisonSummary> {
  return invoke<ComparisonSummary>('compare_snapshots', { from, to })
}

/** The report of the comparison in `arena`: `limit` places each way. */
export function comparisonReport(arena: number, basis: SizeBasis, limit: number): Promise<Report> {
  return invoke<Report>('comparison_report', { arena, basis, limit })
}

/** Who is eating the disk in the comparison or the view of what was written
 * in `arena`: `limit` lines each way. */
export function topGrowth(view: View, arena: number, basis: SizeBasis, limit: number): Promise<Top> {
  return invoke<Top>('top_growth', { view, arena, basis, limit })
}

/** Where a finding is listed. Mirrors `Group` in midda-core, in the order
 * `Group::ALL` lists them. */
export type Group =
  | 'dependencies'
  | 'build'
  | 'caches'
  | 'repositories'
  | 'browser-caches'
  | 'recycle-bin'
  | 'temporary'
  | 'windows'
  | 'crash-reports'
  | 'downloads'
  | 'leftovers'

/** How careful to be. Mirrors `Risk`: with `safe` nothing anyone needs is
 * lost; `caution` may not come back as it was, or may be the only copy. */
export type Risk = 'safe' | 'caution'

/** What deleting a finding takes. Mirrors `Goes`: the entry itself, or what
 * is in the folder - `taken` of the `of` entries in it - which stays. */
export type Goes = { kind: 'whole' } | { kind: 'contents'; taken: number; of: number }

/** A cache's own cleanup, before its tool is asked. Mirrors `OwnCleanup`. */
export interface CleanupRow {
  /** The command with the first of its tools: `pnpm store prune`. */
  line: string
  explain: string
}

/** One entry a rule found. Mirrors `FindingRow`, and `Described` in
 * midda-core's findings, which it carries. */
export interface FindingRow {
  /** The entry, in the tree of the folder as it is: for a folder that is
   * emptied, the folder. */
  id: number
  path: string
  /** The rule's id, and what it calls what it found. */
  rule: string
  name: string
  group: Group
  risk: Risk
  /** What brings it back, when one command does. */
  command: string | null
  /** What it is, how it comes back and what is lost. */
  explain: string
  /** What else is said of this one: what its check saw, or how much of the
   * folder goes. */
  detail: string | null
  goes: Goes
  folder: boolean
  /** What the tree counts for what goes. */
  holds: Size
  /** What deleting it would give back: what it holds less the files with a
   * name somewhere else. */
  frees: Size
  /** How many entries go. */
  entries: number
  /** When anything that goes was last written, as milliseconds since the
   * epoch. */
  subtreeModified: number | null
  cleanup: CleanupRow | null
  /** How it goes unless the reader says otherwise: for good when it comes
   * back as it was, into the Recycle Bin when it may not. */
  way: Way
  /** Why it cannot go to the Recycle Bin, when it cannot. */
  binRefused: string | null
}

/** One group of findings. Mirrors `GroupRow`. */
export interface GroupRow {
  group: Group
  /** The most freed first, up to the limit asked. */
  rows: FindingRow[]
  count: number
  holds: Size
  frees: Size
  /** The findings past the ones listed, and what they free. */
  more: number
  moreFrees: Size
}

/** What can go in the folder as it is. Mirrors `FindingsSummary`. */
export interface FindingsSummary {
  arena: number
  /** The version of the tree these are of. */
  version: number
  groups: GroupRow[]
  count: number
  holds: Size
  frees: Size
  /** What the findings that come back as they were free. */
  safe: Size
  /** What the findings to look at first free. */
  caution: Size
  /** In a picture from a file, the entries a rule names that only their files
   * could say more of, and which are not listed. */
  unasked: number
}

/** Whether a cleanup would run on its folder. Mirrors `Reach`. */
export interface Reach {
  /** The command as it would run. */
  line: string
  /** The folder the tool says it cleans, when it said. */
  cleans: string | null
  /** Why it would not run on this folder, when it would not. */
  refused: string | null
}

/** What a cleanup did. Mirrors `Ran`. */
export interface Ran {
  line: string
  succeeded: boolean
  /** The end of what the tool printed. */
  output: string
}

/** What a cleanup did, and how much came back. Mirrors `Cleaned`. */
export interface Cleaned {
  ran: Ran
  /** What the folder held before, and holds now, read again whole. */
  before: Size
  after: Size
}

/** How an entry goes. Mirrors `Way`: deleted for good - the space comes back
 * now - or moved to the Recycle Bin, where it can be restored and the space
 * comes back when the bin is emptied. */
export type Way = 'for-good' | 'recycle-bin'

/** Why something stayed where it was. Mirrors `delete::Left`. */
export type Stayed = 'in-use' | 'denied' | 'not-recycled' | 'failed'

/** What stayed for one reason. Mirrors `delete::Kept`. */
export interface StayedRow {
  why: Stayed
  entries: number
  bytes: number
  /** The first of them, and what the volume said. */
  first: string | null
}

/** What deleting one entry did. Mirrors `Removed`. */
export interface Removed {
  files: number
  bytes: number
  folders: number
  links: number
  /** Entries moved to the Recycle Bin whole. */
  recycled: number
  left: StayedRow[]
  stopped: boolean
}

/** What deleting one finding did, measured. Mirrors `DeletedItem`. */
export interface DeletedItem {
  path: string
  name: string
  way: Way
  removed: Removed
  before: Size
  after: Size
}

/** What deleting the findings picked did. Mirrors `DeletedRow`. */
export interface DeletedRow {
  items: DeletedItem[]
  stopped: boolean
  /** What went for good, and what was moved to the bin: before less after. */
  freed: Size
  binned: Size
  /** Why the log of deletions could not be written, when it could not. */
  unlogged: string | null
}

/** One finding picked, and how it goes. Mirrors `Pick`. */
export interface Pick {
  id: number
  way: Way
}

/** One entry midda deleted, as the log keeps it. Mirrors `Deletion`. */
export interface Deletion {
  /** When, as milliseconds since the epoch. */
  at: number
  path: string
  name: string
  rule: string
  risk: Risk
  way: Way
  goes: Goes
  /** What it took on disk before, and what of that went. */
  held: number
  gone: number
  /** How many entries stayed. */
  left: number
  /** How it comes back: what to run, and where. */
  command: string | null
  runIn: string | null
  explain: string
}

/** The log of deletions. Mirrors `DeletionLog`. */
export interface DeletionLog {
  /** The latest first, up to the limit asked. */
  rows: Deletion[]
  count: number
  /** What the deletions for good gave back, in all. */
  freed: number
  file: string
}

/** Deletes the findings picked, each its way, and reads each again. */
export function deleteFindings(arena: number, picks: Pick[]): Promise<DeletedRow> {
  return invoke<DeletedRow>('delete_findings', { arena, picks })
}

/** Asks the deletion running to stop after the file it is on. */
export function cancelDelete(): Promise<void> {
  return invoke<void>('cancel_delete')
}

/** One file of a set of copies. Mirrors `CopyRow`. */
export interface CopyRow {
  id: number
  path: string
  size: Size
  modified: number | null
  /** How many names it has on the volume: one with more is kept, never
   * linked - its bytes would stay under the others. */
  names: number
}

/** Files that hold the same bytes, the one kept by default first. Mirrors
 * `CopiesRow`. */
export interface CopiesRow {
  key: string
  /** The file kept unless the reader says otherwise. */
  kept: CopyRow
  /** Every file, that one first. */
  files: CopyRow[]
  /** What the copies take, and what linking them to the first gives back. */
  holds: Size
  frees: Size
}

/** The reader's files that are copies of each other. Mirrors
 * `CopiesSummary`. */
export interface CopiesSummary {
  arena: number
  version: number
  sets: CopiesRow[]
  count: number
  copies: number
  holds: Size
  frees: Size
  more: number
  moreFrees: Size
  unread: number
  firstUnread: string | null
  /** Why the volume cannot give a file a second name, when it cannot. */
  refused: string | null
  /** The shortest file looked at, in bytes. */
  smallest: number
}

/** The copies picked of one set, and the file they become names of.
 * Mirrors `LinkPick`. */
export interface LinkPick {
  kept: number
  copies: number[]
}

/** What linking one copy did. Mirrors `LinkedItem`. */
export interface LinkedItem {
  path: string
  kept: string
  freed: number
  /** Why it was not linked, when it was not. */
  unlinked: string | null
}

/** What linking the copies picked did. Mirrors `LinkedRow`. */
export interface LinkedRow {
  items: LinkedItem[]
  linked: number
  freed: number
  stopped: boolean
}

/** The reader's files in the folder as it is in `arena` that are copies of
 * each other: `limit` sets, or every one with `whole`. The first ask
 * reads the files, and `scanProgress` says how far it is. */
export function duplicates(arena: number, basis: SizeBasis, limit: number, whole: boolean): Promise<CopiesSummary> {
  return invoke<CopiesSummary>('duplicates', { arena, basis, limit, whole })
}

/** Stops the search for copies running, and every ask waiting for it. */
export function cancelSearch(): Promise<void> {
  return invoke<void>('cancel_search')
}

/** Whether a refusal means the reader stopped the search. */
export function isStopped(cause: unknown): boolean {
  return cause === 'stopped'
}

/** Makes each copy picked a second name of the file kept for it, once it is
 * checked byte for byte, and reads both again. */
export function linkCopies(arena: number, picks: LinkPick[]): Promise<LinkedRow> {
  return invoke<LinkedRow>('link_copies', { arena, picks })
}

/** Asks the linking running to stop. */
export function cancelLink(): Promise<void> {
  return invoke<void>('cancel_link')
}

/** What midda has deleted, the latest first, `limit` of it. */
export function deletionLog(limit: number): Promise<DeletionLog> {
  return invoke<DeletionLog>('deletion_log', { limit })
}

/** What the rules find in the folder as it is in `arena`: `limit` findings
 * of each group, every one of `whole`. */
export function findings(arena: number, basis: SizeBasis, limit: number, whole: Group | null): Promise<FindingsSummary> {
  return invoke<FindingsSummary>('findings', { arena, basis, limit, whole })
}

/** Who the bytes are for. Mirrors `Consumer` in midda-core. */
export type Consumer =
  | 'system'
  | 'programs'
  | 'games'
  | 'development'
  | 'browsers'
  | 'virtual-disks'
  | 'media'
  | 'documents'
  | 'unrecognised'

/** A place that holds a sizeable part of one consumer. Mirrors `FillLine`. */
export interface FillLine {
  /** The entry to open: the place the line is, its folder, or the root for
   * the root's own files. */
  id: number
  path: string
  /** What a place calls it, when one does. */
  name: string | null
  /** What it holds of the consumer, on the size shown. */
  bytes: number
  /** The line is the files directly in the root. */
  loose: boolean
}

/** One consumer of the folder. Mirrors `FillShare`. */
export interface FillShare {
  consumer: Consumer
  label: string
  /** What is in it, in a line. */
  about: string
  size: Size
  /** What of it a tool makes again: what its findings free. */
  frees: Size
  /** What compacting its virtual disks gives back, when worth saying: only
   * the virtual disks have it. */
  compacts: number | null
  /** The places that hold the most of it, up to the limit asked. */
  lines: FillLine[]
  /** How many places past the ones listed. */
  more: number
  /** What no place names, in pieces under `threshold` each. */
  rest: number
  threshold: number
}

/** The size of a volume and what it has free. Mirrors `SpaceRow`. */
export interface SpaceRow {
  total: number
  free: number
}

/** What fills the folder as it is. Mirrors `Fills`. */
export interface Fills {
  arena: number
  version: number
  /** What the folder holds: what the shares add up to. */
  total: Size
  /** The volume's size and free space, when the folder is a whole volume. */
  space: SpaceRow | null
  /** Each consumer that holds anything, the most first. */
  shares: FillShare[]
  /** Why it is as full as it is, as a paragraph - always on disk. */
  story: string
  /** The paragraph and every consumer's places, as Markdown, for an assistant. */
  brief: string
}

/** What fills the folder as it is in `arena`: each consumer with `limit` of
 * its places, every one of `whole`'s, and why it is as full as it is. */
export function fills(arena: number, basis: SizeBasis, limit: number, whole: Consumer | null): Promise<Fills> {
  return invoke<Fills>('fills', { arena, basis, limit, whole })
}

/** Whether the cleanup of finding `id` would run: asks its tool where it
 * cleans, which only prints. */
export function cleanupReach(arena: number, id: number): Promise<Reach> {
  return invoke<Reach>('cleanup_reach', { arena, id })
}

/** Runs the cleanup of finding `id` and reads its folder again. */
export function runCleanup(arena: number, id: number): Promise<Cleaned> {
  return invoke<Cleaned>('run_cleanup', { arena, id })
}

/** Whose machine a virtual disk is. Mirrors `vdisk::Owner`. */
export type Owner = 'docker' | 'wsl' | 'hyper-v'

/** A virtual disk, read inside. Mirrors `DiskRow`. */
export interface DiskRow {
  /** The file, in the tree of the folder as it is. */
  id: number
  path: string
  /** What it is: `Docker's disk`. */
  name: string
  owner: Owner | null
  /** `VHDX`, when midda knows the kind of file. */
  format: string | null
  /** What the file takes. */
  file: Size
  /** What is inside, as measured. */
  inside: string
  /** Why the file is larger, and what compacting does. */
  explain: string
  /** What compacting gives back now, when that was measured - on disk. */
  givesBack: number | null
  /** Whether that is worth compacting for. */
  worth: boolean
  /** What has to stop first. */
  first: string | null
  /** What compacts it, for an administrator PowerShell. */
  script: string | null
}

/** The virtual disks of the folder as it is. Mirrors `Disks`. */
export interface Disks {
  arena: number
  version: number
  /** The largest first. */
  disks: DiskRow[]
  /** What compacting the ones worth it gives back. */
  givesBack: number
}

/** The virtual disks of the folder as it is, each read inside. */
export function disks(arena: number): Promise<Disks> {
  return invoke<Disks>('disks', { arena })
}

/** One kind of thing Docker keeps that nothing uses. Mirrors `PruneRow`. */
export interface PruneRow {
  what: string
  count: number
  bytes: number
  risk: Risk
  /** What removes them - or, for volumes, what lists them to look at. */
  command: string
  explain: string
}

/** What Docker keeps, as its engine says. Mirrors `DockerRow`. */
export interface DockerRow {
  size: number
  /** What of it nothing uses, the safest first. */
  prunes: PruneRow[]
  /** What a prune is followed by. */
  after: string
}

/** What Docker keeps and what of it nothing uses, asked of its engine. */
export function dockerUsage(): Promise<DockerRow> {
  return invoke<DockerRow>('docker_usage')
}

/** One band of the strata. Mirrors `Layer`. */
export interface Layer {
  stratum: Stratum
  size: Size
  files: number
}

/** Why an entry is not offered for compression. Mirrors `Why`. */
export type NotCompressed = { why: 'volume'; detail: string } | { why: 'windows' } | { why: 'compressed' } | { why: 'nothing' }

/** One fossil. Mirrors `FossilRow`. */
export interface FossilRow {
  id: number
  path: string
  isDirectory: boolean
  size: Size
  entries: number
  /** When anything in it was last written, and when a file in it was opened. */
  written: number | null
  opened: number | null
  /** What compressing it would read, when it can be compressed. */
  compresses: Size | null
  notCompressed: NotCompressed | null
  /** What a rule calls it, when a rule finds it whole. */
  finding: string | null
}

/** How old the layers of the folder are. Mirrors `LayersSummary`. */
export interface LayersSummary {
  arena: number
  version: number
  /** The bytes by how long ago each file was written, the youngest first. */
  strata: Layer[]
  fossils: FossilRow[]
  count: number
  size: Size
  more: number
  moreSize: Size
  accessKept: boolean
  /** Why nothing on this volume can be compressed, when nothing can. */
  compressRefused: string | null
}

/** Why a file was left as it was. Mirrors `Left`. */
export type Left =
  | 'compressed'
  | 'placeholder'
  | 'elsewhere'
  | 'sparse'
  | 'virtual-disk'
  | 'packed'
  | 'encrypted'
  | 'in-use'
  | 'denied'
  | 'failed'

/** The files left as they were for one reason. Mirrors `Kept`. */
export interface KeptRow {
  why: Left
  files: number
  bytes: number
  /** The first refusal the volume gave, when it gave one. */
  first: string | null
}

/** What compressing did. Mirrors `Compressed`. */
export interface Compressed {
  files: number
  bytes: number
  folders: number
  left: KeptRow[]
  stopped: boolean
}

/** What compressing did, and how much came back. Mirrors `CompressedRow`. */
export interface CompressedRow {
  done: Compressed
  before: Size
  after: Size
}

/** How old the layers of the folder as it is in `arena` are: the strata and
 * the `limit` largest fossils. */
export function layers(arena: number, basis: SizeBasis, limit: number): Promise<LayersSummary> {
  return invoke<LayersSummary>('layers', { arena, basis, limit })
}

/** Compresses entry `id` with NTFS compression and reads it again. */
export function compressEntry(arena: number, id: number): Promise<CompressedRow> {
  return invoke<CompressedRow>('compress_entry', { arena, id })
}

/** Asks the compression running to stop after the file it is on. */
export function cancelCompress(): Promise<void> {
  return invoke<void>('cancel_compress')
}

/** Picks the size a basis names out of a row. */
export function sizeOf(row: Row, basis: SizeBasis): number {
  return basis === 'allocated' ? row.allocated : row.logical
}

/** Picks the size a basis names out of a pair of sizes. */
export function pick(size: Size, basis: SizeBasis): number {
  return basis === 'allocated' ? size.allocated : size.logical
}

/** How much a row of a comparison grew on `basis` — negative for one that
 * shrank or went — or `null` outside a comparison. */
export function growthOf(row: Row, basis: SizeBasis): number | null {
  return row.compared === null ? null : sizeOf(row, basis) - pick(row.compared.before, basis)
}

/** The order a comparison opens in: what grew most, first. */
export const GROWTH_SORT: Sort = { key: 'growth', direction: 'descending' }

/** The order a freshly opened folder is shown in: biggest on disk first. */
export const DEFAULT_SORT: Sort = { key: 'allocated', direction: 'descending' }

/**
 * The sort a click on `key` produces, given what is sorted now.
 *
 * Mirrors `Sort::toggled` in the core, and is checked against it by
 * `src/sort.test.ts`: the window decides this locally so a header click does
 * not wait on a round trip, and two copies of a rule drift unless something
 * holds them together.
 */
export function toggleSort(sort: Sort, key: SortKey): Sort {
  if (sort.key === key) {
    return { key, direction: sort.direction === 'ascending' ? 'descending' : 'ascending' }
  }
  return { key, direction: naturalDirection(key) }
}

/** The direction a column is first shown in when it is picked. */
export function naturalDirection(key: SortKey): Direction {
  // "Which of these is big" and "what changed lately" are largest-first
  // questions; the alphabet runs one way.
  return key === 'name' ? 'ascending' : 'descending'
}

/** One of the reader's own rules files. Mirrors `RulesFileRow`. */
export interface RulesFileRow {
  name: string
  rules: number
  places: number
  keeps: number
  /** Why it was not taken into the set, when it was not. */
  refused: string | null
}

/** One keep. Mirrors `KeepRow`. */
export interface KeepRow {
  paths: string[]
  why: string | null
  /** The file it is written in. */
  file: string
  /** Whether the window wrote it, and can let it go. */
  mine: boolean
}

/** The reader's own rules. Mirrors `OwnRules`. */
export interface OwnRules {
  /** Where they are kept. */
  folder: string
  files: RulesFileRow[]
  keeps: KeepRow[]
}

/** The reader's own rules files and what they keep. */
export function ownRules(): Promise<OwnRules> {
  return invoke<OwnRules>('own_rules')
}

/** Reads the rules folder again, after the reader changed it by hand. */
export function readRulesAgain(): Promise<OwnRules> {
  return invoke<OwnRules>('read_rules_again')
}

/** Copies the rules file at `path` into the folder, once it reads with the
 * rest; rejects with why it was not taken. */
export function addRulesFile(path: string): Promise<OwnRules> {
  return invoke<OwnRules>('add_rules_file', { path })
}

/** Saves a copy of the reader's file `name` at `to`. */
export function saveRulesFile(name: string, to: string): Promise<void> {
  return invoke<void>('save_rules_file', { name, to })
}

/** Sends the reader's file `name` to the Recycle Bin. */
export function removeRulesFile(name: string): Promise<OwnRules> {
  return invoke<OwnRules>('remove_rules_file', { name })
}

/** Opens the rules folder in Explorer. */
export function openRulesFolder(): Promise<void> {
  return invoke<void>('open_rules_folder')
}

/** Keeps the entry `id` of the folder as it is in `arena`: never a finding
 * again, nor anything in it. */
export function keepEntry(arena: number, id: number, why: string | null): Promise<OwnRules> {
  return invoke<OwnRules>('keep_entry', { arena, id, why })
}

/** Stops keeping `path`, which the window kept. */
export function letGo(path: string): Promise<OwnRules> {
  return invoke<OwnRules>('let_go', { path })
}