import { useEffect, useState } from 'react'

import { Segment, SegmentedControl } from '@/components/ui/segmented-control'
import { ComparisonReport } from '@/ComparisonReport'
import { Duplicates } from '@/Duplicates'
import { EntryTable } from '@/EntryTable'
import { Layers } from '@/Layers'
import { SafeToDelete } from '@/SafeToDelete'
import { TopGrowth } from '@/TopGrowth'
import { Treemap } from '@/Treemap'
import { WhatFills } from '@/WhatFills'
import type {
  ChangesSummary,
  ComparisonSummary,
  CompressingRow,
  DeletingRow,
  LinkingRow,
  Row,
  ScanResult,
  SearchingRow,
  Size,
  SizeBasis,
  Sort,
  SortKey,
  View,
} from '@/core'
import { findings, growthOf, pick, sizeOf } from '@/core'
import { describeChanges, describeComparison, describeOverhead, describeScan, explainSize, formatBytes, formatCount, formatSigned } from '@/format'

/**
 * How a view is shown: the folder's tree, with the picture; who is eating
 * the disk, as a list, and - a comparison only - the page of what came back
 * and from where; or - the folder as it is only - what fills it, what can
 * go, and which of its files are copies of each other. In the view of what
 * is untouched, `top` is its fossils.
 */
export type Shape = 'top' | 'tree' | 'report' | 'fills' | 'safe' | 'copies'

interface RowsProps {
  /** Which tree is shown: the folder as it is, or what was written lately. */
  view: View
  /** Which reading of that tree the ids are from. */
  arena: number
  /** Moves whenever the tree changed. */
  version: number
  result: ScanResult
  /** What was written lately, when that is the view. */
  changes: ChangesSummary | null
  /** The span the view of what changed covers, in hours. */
  hours: number
  /** Two pictures compared, when that is the view. */
  comparison: ComparisonSummary | null
  /** A compression running now, as the session says. */
  compressing: CompressingRow | null
  /** A deletion running now, as the session says - followed on the page of what can go. */
  deleting: DeletingRow | null
  /** A search for copies running now, and copies being linked - followed on the page of copies. */
  searching: SearchingRow | null
  linking: LinkingRow | null
  /** How the view of growth on screen is shown. */
  shape: Shape
  onShape: (shape: Shape) => void
  /** A line of the list or a place in the report was chosen: show it in
   * the view's tree. */
  onOpenPlace: (id: number) => void
  /** The scan root down to what is on screen. */
  trail: Row[]
  showing: Row
  sort: Sort
  basis: SizeBasis
  /** The entry both views have highlighted, if any. */
  selected: Row | null
  onSortChange: (key: SortKey) => void
  onDescend: (row: Row) => void
  onDescendById: (id: number) => void
  onSelect: (row: Row | null) => void
  onSelectById: (id: number | null) => void
}

/**
 * What the scan found: what it costs, how it was read, and the two views of
 * what is inside. Where you are is the title bar's to say.
 *
 * Both at once, deliberately. The table answers "which of these is biggest" one
 * row at a time and can be read; the picture answers "what does this folder
 * look like" before a word has been read. Neither is a mode — a product that
 * made them tabs would make the reader choose between the question and the
 * answer.
 */
export function Rows({
  view,
  arena,
  version,
  result,
  changes,
  hours,
  comparison,
  compressing,
  deleting,
  searching,
  linking,
  shape,
  onShape,
  onOpenPlace,
  trail,
  showing,
  sort,
  basis,
  selected,
  onSortChange,
  onDescend,
  onDescendById,
  onSelect,
  onSelectById,
}: RowsProps) {
  const compared = view === 'compare' && comparison !== null ? showing.compared : null
  // What can go, added up, for the switch that opens the list of it: asked
  // again whenever the folder's tree changes, which the core answers from
  // what it worked out last unless the tree did change.
  const [canGo, setCanGo] = useState<Size | null>(null)
  useEffect(() => {
    if (view !== 'index') return
    let current = true
    findings(arena, basis, 0, null)
      .then((summary) => {
        if (current) setCanGo(summary.count > 0 ? summary.frees : null)
      })
      .catch(() => {
        // The next change asks again; the switch shows no figure meanwhile.
      })
    return () => {
      current = false
    }
  }, [view, arena, version, basis])
  /** The switch between the folder's tree, what fills it, what can go in
   * it, and its copies. */
  // A picture from a file has no files here to compare byte for byte.
  const picture = result.picture !== null
  const indexShapes = (
    <SegmentedControl
      aria-label="How to show the folder"
      className="ml-auto"
      value={shape === 'safe' || shape === 'fills' || shape === 'copies' ? shape : 'tree'}
      onValueChange={(next) => {
        if (next === 'tree' || next === 'fills' || next === 'safe' || next === 'copies') onShape(next)
      }}
    >
      <Segment value="tree">Tree</Segment>
      <Segment value="fills">What fills it</Segment>
      <Segment value="safe">
        Safe to delete
        {canGo !== null && <span className="tabular ml-1.5 text-accent">{formatBytes(pick(canGo, basis))}</span>}
      </Segment>
      {!picture && <Segment value="copies">Duplicates</Segment>}
    </SegmentedControl>
  )
  // In a comparison the bars are shares of what moved in the folder, as the
  // tiles are; in the view of what is untouched, of what of it is; anywhere
  // else, of what it holds.
  const untouched = view === 'old' ? showing.untouched : null
  const total = compared !== null ? pick(compared.moved, basis) : untouched !== null ? pick(untouched, basis) : sizeOf(showing, basis)
  const overhead = compared === null ? describeOverhead(showing.logical, showing.allocated) : null
  // Why this entry in particular is unusual, when it is one — a folder carries
  // no traits, so in practice this speaks for a file the reader has descended
  // to rather than for a directory.
  const explanation = explainSize(showing.traits, showing.links)
  // `skipped` and the shared-bytes count are both for the whole scan, so they
  // are only true of the scan root. Repeating them inside every folder would
  // read as a claim about that folder, which nothing here knows.
  const atRoot = trail.length === 1
  const lately = view === 'changes' && changes !== null
  const old = view === 'old'
  const elsewhere = lately || compared !== null || old
  const showsSkipped = !elsewhere && atRoot && result.skipped > 0
  const showsShared = !elsewhere && atRoot && result.sharedNames > 0
  // The scan-level sentence counts the names and the bytes; the entry-level one
  // only says that something inside is shared. Showing both at the root puts
  // the weaker claim beside the stronger one, saying the same thing twice.
  const showsExplanation = explanation !== null && !showsShared && compared === null

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      {/* A comparison says what its numbers are first, and offers its other
          shapes: the list of who is eating the disk, and the page that
          answers "how much came back, and from where". */}
      {compared !== null && comparison !== null && (
        <div className="flex shrink-0 flex-wrap items-center gap-x-4 gap-y-1 border-b border-line px-4 py-2 text-xs text-dim">
          {shape === 'tree' ? (
            <>
              <span className="tabular text-sm">
                <span className={`font-medium ${(growthOf(showing, basis) ?? 0) > 0 ? 'text-bad' : (growthOf(showing, basis) ?? 0) < 0 ? 'text-good' : 'text-text'}`}>
                  {formatSigned(growthOf(showing, basis) ?? 0)}
                </span>{' '}
                · {formatBytes(pick(compared.before, basis))} → {formatBytes(sizeOf(showing, basis))}
              </span>
              {describeComparison(
                {
                  ...comparison,
                  // At the root, the comparison's own totals; below it, this
                  // folder's, which split into grown and freed exactly: what
                  // moved is the two added, the growth the two apart.
                  totals: atRoot
                    ? comparison.totals
                    : {
                        before: compared.before,
                        now: { logical: showing.logical, allocated: showing.allocated },
                        ...apart(compared.before, { logical: showing.logical, allocated: showing.allocated }, compared.moved),
                        new: 0,
                        gone: 0,
                        changed: 0,
                      },
                },
                basis,
              )
                .slice(0, atRoot ? undefined : 1)
                .map((part) => (
                  <span key={part}>{part}</span>
                ))}
            </>
          ) : (
            <span className="text-sm text-text">{shape === 'top' ? 'Who is eating the disk, and how fast' : 'One page: what came back, and from where'}</span>
          )}
          <SegmentedControl
            aria-label="How to show the comparison"
            className="ml-auto"
            value={shape}
            onValueChange={(next) => {
              if (next === 'top' || next === 'tree' || next === 'report') onShape(next)
            }}
          >
            <Segment value="top">Top</Segment>
            <Segment value="tree">Tree</Segment>
            <Segment value="report">Report</Segment>
          </SegmentedControl>
        </div>
      )}

      {/* What was written lately says what its numbers are first, at every
          shape, and offers the list beside the tree. */}
      {lately && (
        <div className="flex shrink-0 flex-wrap items-center gap-x-4 gap-y-1 border-b border-line px-4 py-2 text-xs text-dim">
          {shape === 'tree' && (
            <span className="tabular text-sm">
              <span className="font-medium text-text">{formatBytes(total)}</span> · {formatCount(showing.entries)} entries
            </span>
          )}
          {describeChanges(changes, hours).map((part) => (
            <span key={part}>{part}</span>
          ))}
          <SegmentedControl
            aria-label="How to show what was written"
            className="ml-auto"
            value={shape === 'report' ? 'top' : shape}
            onValueChange={(next) => {
              if (next === 'top' || next === 'tree') onShape(next)
            }}
          >
            <Segment value="top">Top</Segment>
            <Segment value="tree">Tree</Segment>
          </SegmentedControl>
        </div>
      )}

      {/* What is untouched says what its numbers are, and offers its fossils
          beside its tree. */}
      {old && (
        <div className="flex shrink-0 flex-wrap items-center gap-x-4 gap-y-1 border-b border-line px-4 py-2 text-xs text-dim">
          {shape === 'tree' ? (
            <span className="tabular text-sm">
              <span className="font-medium text-text">{formatBytes(total)}</span> untouched for a year · {formatBytes(sizeOf(showing, basis))} in all
            </span>
          ) : (
            <span className="text-sm text-text">What nothing has written to in a year, and how old the rest is</span>
          )}
          <SegmentedControl
            aria-label="How to show what is untouched"
            className="ml-auto"
            value={shape === 'tree' ? 'tree' : 'top'}
            onValueChange={(next) => {
              if (next === 'top' || next === 'tree') onShape(next)
            }}
          >
            <Segment value="top">Fossils</Segment>
            <Segment value="tree">Tree</Segment>
          </SegmentedControl>
        </div>
      )}

      {view === 'index' && (shape === 'safe' || shape === 'fills' || shape === 'copies') && (
        <div className="flex shrink-0 flex-wrap items-center gap-x-4 gap-y-1 border-b border-line px-4 py-2 text-xs text-dim">
          <span className="text-sm text-text">
            {shape === 'safe'
              ? picture
                ? 'What could go on that disk, and how each comes back'
                : 'What can go, and how each comes back'
              : shape === 'fills'
                ? 'Who the space is for, and why it is full'
                : 'Copies of the same bytes, each made one file'}
          </span>
          {indexShapes}
        </div>
      )}

      {old && shape !== 'tree' ? (
        <Layers
          arena={arena}
          version={version}
          basis={basis}
          root={trail[0]?.path ?? showing.path}
          picture={picture}
          compressing={compressing}
          onOpen={onOpenPlace}
        />
      ) : view === 'index' && shape === 'safe' ? (
        <SafeToDelete
          arena={arena}
          version={version}
          basis={basis}
          root={trail[0]?.path ?? showing.path}
          picture={picture}
          deleting={deleting}
          onOpen={onOpenPlace}
        />
      ) : view === 'index' && shape === 'copies' ? (
        <Duplicates
          arena={arena}
          version={version}
          basis={basis}
          root={trail[0]?.path ?? showing.path}
          searching={searching}
          linking={linking}
          onOpen={onOpenPlace}
        />
      ) : view === 'index' && shape === 'fills' ? (
        <WhatFills
          arena={arena}
          version={version}
          basis={basis}
          root={trail[0]?.path ?? showing.path}
          onOpen={onOpenPlace}
          onSafe={() => onShape('safe')}
        />
      ) : compared !== null && comparison !== null && shape === 'report' ? (
        <ComparisonReport summary={comparison} basis={basis} root={trail[0]?.path ?? showing.path} onOpen={onOpenPlace} />
      ) : (compared !== null && comparison !== null) || lately ? (
        shape !== 'tree' ? (
          <TopGrowth
            view={lately ? 'changes' : 'compare'}
            arena={arena}
            basis={basis}
            root={trail[0]?.path ?? showing.path}
            comparison={lately ? null : comparison}
            hours={hours}
            onOpen={onOpenPlace}
          />
        ) : (
          tree()
        )
      ) : (
        tree()
      )}
    </div>
  )

  /** The folder as a table and a picture, side by side. */
  function tree() {
    return (
      <>
        {/* One strip: what this folder costs first, then how the numbers were
            read and anything about them that needs saying. It was two - a trail
            with the total, and the notes under it - until the trail moved up
            into the title bar, and a strip holding only a total is a strip of
            screen spent on one number. */}
        {compared === null && !lately && !old && (
          <div className="flex shrink-0 flex-wrap items-baseline gap-x-4 gap-y-1 border-b border-line px-4 py-2 text-xs text-dim">
            <span className="tabular text-sm">
              <span className="font-medium text-text">{formatBytes(total)}</span> · {formatCount(showing.entries)} entries
            </span>
            {/* How the numbers were read, at the root: the same answer arrives in
                minutes or in seconds, and a fallback from the fast way is said
                rather than left to look like a slow disk. */}
            {atRoot && <span>{describeScan(result.scannedBy, result.elapsedMs)}</span>}
            {atRoot && result.fallback !== null && <span className="text-warn">{result.fallback}</span>}
            {overhead !== null && <span>{overhead}</span>}
            {showsExplanation && <span>{explanation}</span>}
            {result.clusterBytes !== null && overhead !== null && <span>cluster {formatBytes(result.clusterBytes)}</span>}
            {/* The difference between midda's total and a naive one, stated rather
                than silently applied. A volume holding a package manager's store
                can double under a scanner that counts every name of a hard-linked
                file, and a reader comparing two tools should be able to see which
                of them is explaining itself. */}
            {showsShared && (
              <span>
                {formatCount(result.sharedNames)} {result.sharedNames === 1 ? 'entry is another name' : 'entries are other names'} for bytes counted
                elsewhere — {formatBytes(result.sharedReclaimed)} not counted twice
              </span>
            )}
            {/* A scan of a system volume always refuses something. Saying so is
                the difference between a total that is short and a total that is
                quietly wrong. Only at the scan root: the count is for the whole
                scan, and repeating it inside every folder would read as a claim
                about that folder — which nothing here knows. */}
            {showsSkipped && <span>{formatCount(result.skipped)} entries could not be read in this scan</span>}
            {view === 'index' && indexShapes}
          </div>
        )}

        {/* Side by side above 60rem, stacked below it. The split is the shape of
            the product: the list and the picture are two readings of one folder,
            and a window narrow enough that they would crowd each other gets them
            one after the other rather than one instead of the other. */}
        <div className="grid min-h-0 flex-1 grid-rows-[minmax(0,1fr)_minmax(0,1fr)] lg:grid-cols-[minmax(0,53fr)_minmax(0,47fr)] lg:grid-rows-1">
          <div className="flex min-h-0 min-w-0 flex-col border-b border-line lg:border-b-0 lg:border-r">
            {/* Keyed by the folder and the order: a change to either makes every
                row held meaningless, and a fresh component says that better than
                clearing five pieces of state by hand. */}
            <EntryTable
              key={`${view}:${arena}:${showing.id}:${sort.key}:${sort.direction}`}
              view={view}
              arena={arena}
              version={version}
              parentId={showing.id}
              total={total}
              sort={sort}
              basis={basis}
              selectedId={selected?.id ?? null}
              onSortChange={onSortChange}
              onDescend={onDescend}
              onSelect={onSelect}
            />
          </div>

          <div className="flex min-h-0 min-w-0 flex-col">
            <Treemap
              // Same reasoning as the table: a new folder or a new basis makes
              // every rectangle held meaningless.
              key={`${view}:${arena}:${showing.id}:${basis}`}
              view={view}
              arena={arena}
              version={version}
              parentId={showing.id}
              parentName={showing.name}
              basis={basis}
              selected={selected}
              onDescend={onDescendById}
              onSelect={onSelectById}
            />
          </div>
        </div>
      </>
    )
  }
}

/** What a folder of a comparison held at two moments and moved, split into
 * the part that grew and the part that went: moved is the two added, the
 * growth the two apart. */
function apart(before: Size, now: Size, moved: Size): { grown: Size; freed: Size } {
  const half = (key: keyof Size) => {
    const growth = now[key] - before[key]
    return { grown: (moved[key] + growth) / 2, freed: (moved[key] - growth) / 2 }
  }
  const logical = half('logical')
  const allocated = half('allocated')
  return {
    grown: { logical: logical.grown, allocated: allocated.grown },
    freed: { logical: logical.freed, allocated: allocated.freed },
  }
}
