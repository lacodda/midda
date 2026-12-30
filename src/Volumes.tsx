import { useEffect, useState } from 'react'

import { Button } from '@/components/ui/button'
import { Checkbox } from '@/components/ui/checkbox'
import { RowButton } from '@/components/ui/list-row'
import { folderMenu, setFolderMenu, type LastFolder, type Volume } from '@/core'
import { formatAgo, formatBytes, formatShare } from '@/format'

interface VolumesProps {
  /** Every volume, once they have answered. While they have not, the window
   * is still on its splash, so this screen never draws a wait of its own. */
  volumes: Volume[]
  /** The folder open last time, when it was not one of the drives. */
  last: LastFolder | null
  onPick: (path: string) => void
  onBrowse: () => void
  /** The reader has a picture of a disk in a file. */
  onPicture: () => void
}

/**
 * "Analyze in midda" on Explorer's menu, on or off. midda is a program in a
 * folder rather than an installed one, so nothing has put it there, and the
 * reader does from here.
 */
function FolderMenu() {
  /** Unknown until Windows answers; the box is not drawn before. */
  const [on, setOn] = useState<boolean | null>(null)
  const [failure, setFailure] = useState<string | null>(null)

  useEffect(() => {
    folderMenu()
      .then(setOn)
      .catch(() => undefined)
  }, [])

  if (on === null) return null
  return (
    <div className="text-xs text-dim">
      <Checkbox
        checked={on}
        onCheckedChange={(next) => {
          setFailure(null)
          setFolderMenu(next)
            .then(setOn)
            .catch((cause: unknown) => setFailure(String(cause)))
        }}
      >
        Offer “Analyze in midda” when a folder or a drive is right-clicked in Explorer
      </Checkbox>
      {/* Said once it is on: somebody who looks for it in the short menu and
          does not find it takes it for not having worked. */}
      {on && <p className="mt-1 pl-6">On Windows 11 it is under Show more options, or in the menu Shift and a right click open.</p>}
      {failure !== null && (
        <p role="alert" className="mt-1 pl-6 text-bad">
          {failure}
        </p>
      )}
    </div>
  )
}

/** What is used on a volume, when it could be read. */
function usedOf(volume: Volume): { used: number; share: number } | null {
  if (volume.total === null || volume.free === null || volume.total <= 0) return null
  const used = volume.total - volume.free
  return { used, share: used / volume.total }
}

/**
 * The first screen: where is the space, across every volume at once.
 *
 * The question "which drive should I look at" is nearly always answered by "the
 * one that is nearly full", and a file picker cannot say which that is. So the
 * drives are shown with how full each already is, sorted by what is left rather
 * than by letter — the one about to run out belongs at the top, whatever it is
 * called.
 *
 * This is not the scan. Nothing here has been read: these are the numbers the
 * volume itself reports, which arrive instantly and are the reason the reader
 * can choose before waiting for anything.
 */
export function Volumes({ volumes, last, onPick, onBrowse, onPicture }: VolumesProps) {
  // Fullest first. A volume that would not report its space has no claim on the
  // top of the list, so it sorts last — the same rule the table uses for a row
  // with no date: unknown is not the same as zero.
  const ordered = [...volumes].sort((a, b) => {
    const [left, right] = [usedOf(a), usedOf(b)]
    if (left === null && right === null) return a.path.localeCompare(b.path)
    if (left === null) return 1
    if (right === null) return -1
    return right.share - left.share
  })

  const known = ordered.map(usedOf).filter((space): space is { used: number; share: number } => space !== null)
  const totalUsed = known.reduce((sum, space) => sum + space.used, 0)
  const totalCapacity = ordered.reduce((sum, volume) => sum + (volume.total ?? 0), 0)

  return (
    <div className="mx-auto flex w-full max-w-2xl flex-1 flex-col justify-center gap-6 p-8">
      <div>
        <h1 className="text-lg font-semibold">Where is the space?</h1>
        <p className="mt-1 text-sm text-dim">
          Every volume on this machine, fullest first. Sizes are what the volume gives up, not what a file reads as. Without
          administrator rights the scan walks the filesystem, which is slower and works everywhere.
        </p>
      </div>

      <ul className="flex flex-col gap-2">
        {ordered.map((volume) => {
          const space = usedOf(volume)

          return (
            <li key={volume.path}>
              {/* A choice in a list, so dowel's RowButton, in the card the
                  first screen has always drawn: the border and the room are
                  what make five drives read as five things to pick from. */}
              <RowButton
                onClick={() => onPick(volume.path)}
                className="gap-4 rounded-lg border border-line px-4 py-3 hover:border-line-2"
                description={
                  space !== null && volume.total !== null && volume.free !== null ? (
                    <span className="tabular">
                      {formatBytes(space.used)} used of {formatBytes(volume.total)} · {formatBytes(volume.free)} free
                    </span>
                  ) : (
                    // A drive that is not ready — an empty card reader, a
                    // disconnected share — is offered without numbers rather
                    // than hidden: it is still somewhere a scan could point.
                    'not ready'
                  )
                }
                end={
                  space !== null && (
                    <>
                      <span className="tabular w-12 text-right">{formatShare(space.used, volume.total ?? 0)}</span>
                      <span className="h-1.5 w-32 overflow-hidden rounded-full bg-soft" aria-hidden>
                        <span
                          className={
                            space.share > 0.9 ? 'block h-full bg-bad' : space.share > 0.75 ? 'block h-full bg-warn' : 'block h-full bg-accent'
                          }
                          style={{ width: `${Math.round(space.share * 100)}%` }}
                        />
                      </span>
                    </>
                  )
                }
              >
                {volume.label}
              </RowButton>
            </li>
          )
        })}
        {/* A drive opened last time is above already; a folder has nowhere
            else to be found but the system's picker, one level at a time. */}
        {last !== null && (
          <li>
            <RowButton
              onClick={() => onPick(last.path)}
              className="gap-4 rounded-lg border border-line px-4 py-3 hover:border-line-2"
              description={last.at === null ? 'open last time' : `open last time, ${formatAgo(last.at)}`}
              title={last.path}
            >
              {last.path}
            </RowButton>
          </li>
        )}
      </ul>

      <div className="flex items-baseline justify-between gap-4">
        <span className="flex gap-2">
          <Button variant="ghost" size="sm" onClick={onBrowse}>
            Or choose a folder…
          </Button>
          <Button
            variant="ghost"
            size="sm"
            onClick={onPicture}
            title="A picture of a disk in a file, saved from midda's window or with midda scan --out: another computer's, or this one's as it was."
          >
            Open an index…
          </Button>
        </span>
        {known.length > 1 && totalCapacity > 0 && (
          <span className="tabular text-xs text-dim">
            {formatBytes(totalUsed)} used across {known.length} volumes
          </span>
        )}
      </div>

      <FolderMenu />
    </div>
  )
}
