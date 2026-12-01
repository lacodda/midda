import { useCallback, useEffect, useMemo, useState } from 'react'

import { ActionBar } from '@/components/ui/action-bar'
import { Alert } from '@/components/ui/alert'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Checkbox } from '@/components/ui/checkbox'
import {
  ConfirmDialog,
  ConfirmDialogActions,
  ConfirmDialogBody,
  ConfirmDialogClose,
  ConfirmDialogDescription,
  ConfirmDialogHeader,
  ConfirmDialogPopup,
  ConfirmDialogTitle,
} from '@/components/ui/confirm-dialog'
import { Progress } from '@/components/ui/progress'
import { StatRow, StatTile } from '@/components/ui/stat-tile'
import {
  cancelLink,
  cancelSearch,
  duplicates,
  isStale,
  isStopped,
  linkCopies,
  pick,
  type CopiesRow,
  type CopiesSummary,
  type CopyRow,
  type LinkingRow,
  type SearchingRow,
  type SizeBasis,
} from '@/core'
import { describeLastWritten, describeLinked, formatBytes, formatCount, relativeTo } from '@/format'

/** How many sets are listed before the rest are added up. */
const SETS = 25

/** What linking does to the two paths, said wherever it is offered. */
const PRICE =
  'Linked, a copy and the file kept are one file under two paths: what a program writes through one is in the other, and the copy’s own dates and attributes are the kept file’s. Link what nobody edits - photos, videos, music, archives.'

interface DuplicatesProps {
  arena: number
  /** Moves whenever the folder's tree changed: the copies are asked again,
   * which reads only what changed. */
  version: number
  basis: SizeBasis
  /** The folder opened, as the title names it. */
  root: string
  /** A search running now, as the session says. */
  searching: SearchingRow | null
  /** Copies being linked now, as the session says - followed in the dialog. */
  linking: LinkingRow | null
  /** A file was chosen: the window shows it in the tree. */
  onOpen: (id: number) => void
}

/** A copy picked, with its set and the file it becomes a name of. */
interface Picked {
  set: CopiesRow
  copy: CopyRow
  kept: CopyRow
}

/** The file kept of a set: the reader's choice when it is one of the set,
 * the core's otherwise. */
function keptOf(set: CopiesRow, chosen: ReadonlyMap<string, number>): CopyRow {
  const id = chosen.get(set.key)
  return set.files.find((file) => file.id === id) ?? set.kept
}

/** Whether linking `file` gives anything back: a file with other names
 * keeps its bytes under them. */
function linkable(file: CopyRow, kept: CopyRow): boolean {
  return file.id !== kept.id && file.names === 1
}

/**
 * Copies of the same bytes among the reader's own files, and making each
 * copy a second name of the file kept (ADR 0021).
 *
 * Files of a megabyte or more, found by length, then by their first block,
 * then whole - read once, in the background, the first time this page is
 * open, and afterwards only what changed. Programs' and Windows' files are
 * not looked at: linked, they would be written through by whatever writes
 * the other name.
 *
 * A copy is never deleted here. Linked, its path stays and what it took
 * comes back; the price - one file under two paths from then on - is said
 * on the page and again in the question before anything is linked. Which
 * file is kept, the reader can change: the bytes are the same, and only its
 * dates and attributes are what the others take.
 */
export function Duplicates({ arena, version, basis, root, searching, linking, onOpen }: DuplicatesProps) {
  const [summary, setSummary] = useState<CopiesSummary | null>(null)
  const [failure, setFailure] = useState<string | null>(null)
  /** The reader stopped the search: nothing is asked again until they say. */
  const [stopped, setStopped] = useState(false)
  const [whole, setWhole] = useState(false)
  /** The file kept of each set the reader chose one for, by the set's key -
   * in the ids of `arena`. */
  const [chosen, setChosen] = useState<{ arena: number; kept: ReadonlyMap<string, number> }>({ arena, kept: new Map() })
  /** The copies picked, by id - in the ids of `arena`. */
  const [picked, setPicked] = useState<{ arena: number; ids: ReadonlySet<number> }>({ arena, ids: new Set() })
  const [confirming, setConfirming] = useState<'review' | 'running' | null>(null)
  const [outcome, setOutcome] = useState<{ tone: 'good' | 'warn'; text: string } | null>(null)

  useEffect(() => {
    if (stopped) return
    let current = true
    duplicates(arena, basis, SETS, whole)
      .then((next) => {
        if (current) {
          setSummary(next)
          setFailure(null)
        }
      })
      .catch((cause: unknown) => {
        if (!current || isStale(cause)) return
        if (isStopped(cause)) setStopped(true)
        else setFailure(String(cause))
      })
    return () => {
      current = false
    }
  }, [arena, version, basis, whole, stopped])

  const kept = useMemo(() => (chosen.arena === arena ? chosen.kept : new Map<string, number>()), [chosen, arena])

  /** The picks that are copies listed now, each with the file it is linked
   * to: one that went, or became the file kept, is not picked any more. */
  const picks: Picked[] = useMemo(() => {
    if (picked.arena !== arena || summary?.arena !== arena) return []
    const out: Picked[] = []
    for (const set of summary.sets) {
      const held = keptOf(set, kept)
      for (const copy of set.files) if (picked.ids.has(copy.id) && linkable(copy, held)) out.push({ set, copy, kept: held })
    }
    return out
  }, [picked, summary, arena, kept])

  const toggle = useCallback(
    (ids: number[], on: boolean) =>
      setPicked((held) => {
        const next = new Set(held.arena === arena ? held.ids : [])
        for (const id of ids) {
          if (on) next.add(id)
          else next.delete(id)
        }
        return { arena, ids: next }
      }),
    [arena],
  )

  const keep = useCallback(
    (set: CopiesRow, file: CopyRow) => {
      setChosen((held) => {
        const next = new Map(held.arena === arena ? held.kept : [])
        next.set(set.key, file.id)
        return { arena, kept: next }
      })
      toggle([file.id], false)
    },
    [arena, toggle],
  )

  const link = useCallback(() => {
    setConfirming('running')
    const bySet = new Map<string, { kept: number; copies: number[] }>()
    for (const { set, copy, kept: held } of picks) {
      const entry = bySet.get(set.key) ?? { kept: held.id, copies: [] }
      entry.copies.push(copy.id)
      bySet.set(set.key, entry)
    }
    linkCopies(arena, [...bySet.values()])
      .then((linked) =>
        setOutcome({ tone: linked.items.every((item) => item.unlinked === null) && !linked.stopped ? 'good' : 'warn', text: describeLinked(linked, root) }),
      )
      .catch((cause: unknown) =>
        setOutcome({ tone: 'warn', text: isStale(cause) ? 'The folder changed before anything was linked; pick again.' : `Nothing was linked: ${String(cause)}` }),
      )
      .finally(() => {
        setConfirming(null)
        setPicked({ arena, ids: new Set() })
      })
  }, [arena, picks, root])

  if (failure !== null) return <p className="p-4 text-sm text-bad">{failure}</p>

  const back = picks.reduce((sum, held) => sum + held.copy.size.allocated, 0)
  const refused = summary?.refused ?? null

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="min-h-0 flex-1 overflow-y-auto">
        <div className="mx-auto flex w-full max-w-4xl flex-col gap-6 px-6 py-5">
          <header className="min-w-0">
            <h2 className="truncate text-lg font-semibold" title={root}>
              Copies in {root}
            </h2>
            <p className="text-sm text-dim">
              Your files of {formatBytes(summary?.smallest ?? 1024 * 1024)} or more that hold the same bytes · {basis === 'allocated' ? 'on disk' : 'by size'}
            </p>
          </header>

          {outcome !== null && <Alert tone={outcome.tone}>{outcome.text}</Alert>}

          {stopped ? (
            <div className="flex items-center gap-3">
              <p className="text-sm text-dim">Stopped. What was read is kept: searching again reads on from there.</p>
              <Button variant="soft" size="sm" onClick={() => setStopped(false)}>
                Search again
              </Button>
            </div>
          ) : (
            searching !== null && <Reading searching={searching} />
          )}

          {summary === null && searching === null && !stopped && <Progress label="Looking for files of one length" />}

          {summary !== null && summary.count > 0 && (
            <>
              <StatRow>
                {refused === null ? (
                  <StatTile
                    label="Linking gives back"
                    tone="accent"
                    value={formatBytes(pick(summary.frees, basis))}
                    delta={`${formatCount(summary.copies)} ${summary.copies === 1 ? 'copy' : 'copies'} in ${formatCount(summary.count)} ${summary.count === 1 ? 'set' : 'sets'}`}
                  />
                ) : null}
                <StatTile label="The copies take" value={formatBytes(pick(summary.holds, basis))} delta="beside the file kept of each" />
              </StatRow>
              {refused === null ? (
                <p className="text-xs text-dim">{PRICE}</p>
              ) : (
                <Alert tone="warn" title="These copies cannot be linked here">
                  {refused}. midda links copies and does not delete them; delete the ones you do not need yourself.
                </Alert>
              )}
            </>
          )}

          {summary !== null && summary.count === 0 && (
            <p className="text-sm text-dim">
              No copies: no two of your files of {formatBytes(summary.smallest)} or more hold the same bytes. Windows&rsquo; and programs&rsquo; files are not
              looked at, nor what a rule finds whole - a copy inside a node_modules goes with it.
            </p>
          )}

          {summary !== null && summary.unread > 0 && (
            <p className="text-xs text-dim">
              {formatCount(summary.unread)} {summary.unread === 1 ? 'file' : 'files'} could not be read and {summary.unread === 1 ? 'is' : 'are'} compared with
              nothing{summary.firstUnread !== null && ` - ${relativeTo(root, summary.firstUnread)}`}.
            </p>
          )}

          {summary?.sets.map((set) => (
            <CopySet
              key={set.key}
              set={set}
              kept={keptOf(set, kept)}
              basis={basis}
              root={root}
              linking={refused === null}
              picked={picked.arena === arena ? picked.ids : new Set()}
              onPick={toggle}
              onKeep={(file) => keep(set, file)}
              onOpen={onOpen}
            />
          ))}

          {summary !== null && summary.more > 0 && (
            <div className="flex items-center gap-3 text-sm text-dim">
              <span className="tabular">{formatBytes(pick(summary.moreFrees, basis))}</span>
              <span>
                in {formatCount(summary.more)} more {summary.more === 1 ? 'set' : 'sets'}
              </span>
              <Button variant="link" className="ml-auto" onClick={() => setWhole(true)}>
                Show all
              </Button>
            </div>
          )}
        </div>
      </div>

      {picks.length > 0 && (
        <ActionBar position="bottom" justify="between" aria-label="Picked to link" className="px-6">
          <p className="tabular min-w-0 text-sm">
            <span className="font-medium">
              {formatCount(picks.length)} {picks.length === 1 ? 'copy' : 'copies'} picked
            </span>
            <span className="text-dim"> · {formatBytes(back)} back on disk</span>
          </p>
          <div className="flex shrink-0 gap-2">
            <Button variant="ghost" size="sm" onClick={() => setPicked({ arena, ids: new Set() })}>
              Clear
            </Button>
            <Button variant="primary" size="sm" onClick={() => setConfirming('review')} disabled={linking !== null}>
              Link…
            </Button>
          </div>
        </ActionBar>
      )}

      <LinkDialog stage={confirming} picks={picks} back={back} root={root} linking={linking} onLink={link} onClose={() => setConfirming(null)} />
    </div>
  )
}

/** How far the search is, and Stop. */
function Reading({ searching }: { searching: SearchingRow }) {
  return (
    <div className="flex flex-col gap-2">
      <Progress value={searching.of > 0 ? Math.min(searching.bytes, searching.of) : null} max={Math.max(searching.of, 1)} label="Reading files of one length" />
      <div className="flex items-center gap-3">
        <p className="tabular min-w-0 flex-1 text-xs text-dim">
          Reading files of one length to see which hold the same bytes · {formatCount(searching.files)} {searching.files === 1 ? 'file' : 'files'} ·{' '}
          {formatBytes(searching.bytes)} of {formatBytes(searching.of)} so far
        </p>
        <Button variant="ghost" size="sm" onClick={() => void cancelSearch()}>
          Stop
        </Button>
      </div>
    </div>
  )
}

interface CopySetProps {
  set: CopiesRow
  kept: CopyRow
  basis: SizeBasis
  root: string
  /** Whether the volume links at all. */
  linking: boolean
  picked: ReadonlySet<number>
  onPick: (ids: number[], on: boolean) => void
  onKeep: (file: CopyRow) => void
  onOpen: (id: number) => void
}

/** One set: the file kept, and each copy - picked or not, with what linking
 * it gives back - and the word to keep another instead. */
function CopySet({ set, kept, basis, root, linking, picked, onPick, onKeep, onOpen }: CopySetProps) {
  const copies = set.files.filter((file) => linkable(file, kept))
  const ids = copies.map((file) => file.id)
  const count = ids.filter((id) => picked.has(id)).length
  const name = kept.path.split(/[\\/]/).at(-1) ?? kept.path
  const gives = copies.reduce((sum, file) => sum + pick(file.size, basis), 0)
  return (
    <section>
      <div className="mb-2 flex items-center gap-3">
        {linking && ids.length > 0 ? (
          <Checkbox
            checked={count > 0 && count === ids.length}
            indeterminate={count > 0 && count < ids.length}
            onCheckedChange={(on) => onPick(ids, on)}
            aria-label={`Pick every copy of ${name}`}
          />
        ) : (
          <span className="w-4 shrink-0" />
        )}
        <h3 className="flex min-w-0 flex-1 items-baseline gap-2 text-sm font-semibold">
          <span className="truncate">{name}</span>
          <span className="shrink-0 font-normal text-dim">
            · {formatCount(set.files.length)} files of {formatBytes(pick(kept.size, basis))}
          </span>
        </h3>
        {linking && <span className="tabular font-medium text-accent">{formatBytes(gives)}</span>}
      </div>
      <ul className="divide-y divide-line border-y border-line">
        {set.files.map((file) => {
          const isKept = file.id === kept.id
          const relative = relativeTo(root, file.path)
          const written = describeLastWritten(file.modified)
          const canLink = linking && linkable(file, kept)
          return (
            <li key={file.id} className="grid grid-cols-[1rem_minmax(0,1fr)_auto] items-start gap-x-3 px-3 py-2">
              {canLink ? (
                <Checkbox className="mt-0.5" checked={picked.has(file.id)} onCheckedChange={(on) => onPick([file.id], on)} aria-label={`Pick ${relative}`} />
              ) : (
                <span />
              )}
              <div className="min-w-0">
                <div className="flex min-w-0 items-center gap-2">
                  <Button
                    variant="link"
                    className="block min-w-0 truncate text-left font-mono text-xs text-text"
                    title={`${file.path}\nOpen it in the tree`}
                    onClick={() => onOpen(file.id)}
                  >
                    {relative}
                  </Button>
                  {isKept && <Badge variant="accent">Kept</Badge>}
                </div>
                <p className="mt-0.5 text-xs text-dim">
                  {[
                    isKept ? 'The copies become names of this file' : null,
                    !isKept && file.names > 1 ? `Has ${formatCount(file.names)} names: linked, its bytes would stay under the others` : null,
                    written,
                  ]
                    .filter((part) => part !== null)
                    .join(' · ')}
                </p>
              </div>
              {!isKept && (
                <Button variant="ghost" size="sm" onClick={() => onKeep(file)} title="Keep this one, and make the others names of it: the bytes are the same.">
                  Keep this
                </Button>
              )}
            </li>
          )
        })}
      </ul>
    </section>
  )
}

interface LinkDialogProps {
  stage: 'review' | 'running' | null
  picks: Picked[]
  back: number
  root: string
  linking: LinkingRow | null
  onLink: () => void
  onClose: () => void
}

/**
 * The question before anything is linked: every copy picked under the file
 * it becomes a name of, what comes back, and the price said once more.
 * While it runs: how far, and Stop.
 */
function LinkDialog({ stage, picks, back, root, linking, onLink, onClose }: LinkDialogProps) {
  const running = stage === 'running'
  const bySet = new Map<string, { kept: CopyRow; copies: CopyRow[] }>()
  for (const held of picks) {
    const entry = bySet.get(held.set.key) ?? { kept: held.kept, copies: [] }
    entry.copies.push(held.copy)
    bySet.set(held.set.key, entry)
  }
  return (
    <ConfirmDialog open={stage !== null} onOpenChange={(next) => !next && !running && onClose()}>
      <ConfirmDialogPopup size="lg">
        <ConfirmDialogHeader>
          <ConfirmDialogTitle>
            Link {formatCount(picks.length)} {picks.length === 1 ? 'copy' : 'copies'}?
          </ConfirmDialogTitle>
          <ConfirmDialogDescription>
            Each is checked byte for byte against the file kept, then replaced by a second name of it: its path stays, and {formatBytes(back)} comes back on
            disk. {PRICE}
          </ConfirmDialogDescription>
        </ConfirmDialogHeader>
        <ConfirmDialogBody className="flex max-h-[50vh] flex-col gap-4 overflow-y-auto">
          {running ? (
            <Running linking={linking} root={root} />
          ) : (
            [...bySet.entries()].map(([key, { kept, copies }]) => (
              <section key={key}>
                <p className="flex min-w-0 items-center gap-2 text-xs">
                  <Badge variant="accent">Kept</Badge>
                  <span className="truncate font-mono" title={kept.path}>
                    {relativeTo(root, kept.path)}
                  </span>
                </p>
                <ul className="mt-1 divide-y divide-line border-y border-line">
                  {copies.map((copy) => (
                    <li key={copy.id} className="grid grid-cols-[5rem_minmax(0,1fr)] gap-x-3 px-2 py-1.5">
                      <span className="tabular text-right text-xs font-medium">{formatBytes(copy.size.allocated)}</span>
                      <span className="truncate font-mono text-xs" title={copy.path}>
                        {relativeTo(root, copy.path)}
                      </span>
                    </li>
                  ))}
                </ul>
              </section>
            ))
          )}
        </ConfirmDialogBody>
        <ConfirmDialogActions>
          {running ? (
            <Button variant="ghost" onClick={() => void cancelLink()}>
              Stop
            </Button>
          ) : (
            <>
              <Button variant="ghost" render={<ConfirmDialogClose />}>
                Cancel
              </Button>
              <Button variant="primary" onClick={onLink}>
                {picks.length === 1 ? 'Link it' : 'Link them'}
              </Button>
            </>
          )}
        </ConfirmDialogActions>
      </ConfirmDialogPopup>
    </ConfirmDialog>
  )
}

/** How far linking is, as the session says. */
function Running({ linking, root }: { linking: LinkingRow | null; root: string }) {
  if (linking === null) return <Progress label="Linking" />
  return (
    <div className="flex flex-col gap-2">
      <Progress value={linking.of > 0 ? Math.min(linking.bytes, linking.of) : null} max={Math.max(linking.of, 1)} label="Linking" />
      <p className="tabular text-xs text-dim">
        {formatCount(linking.done)} of {formatCount(linking.items)} done · {formatBytes(linking.bytes)} of {formatBytes(linking.of)} compared
      </p>
      <p className="truncate font-mono text-xs text-dim" title={linking.path}>
        {relativeTo(root, linking.path)}
      </p>
    </div>
  )
}
