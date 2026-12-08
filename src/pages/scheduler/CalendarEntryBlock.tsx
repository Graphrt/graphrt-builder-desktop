import type { CSSProperties } from 'react'
import { Link } from 'react-router-dom'
import { joinClassNames } from '@/components/ui'
import type { CalendarEntry, CalendarEntryKind } from '@/lib/scheduleCalendar'
import { routePaths } from '@/routes'

const entryKindClassNames: Record<CalendarEntryKind, string> = {
  done: 'bg-ok-soft !text-ok-deep hover:bg-ok-soft/70',
  failed: 'bg-danger-soft !text-danger-deep hover:bg-danger-soft/70',
  needsYou: 'border border-amber-line bg-amber-soft !text-amber-deep hover:bg-amber-soft/70',
  running: 'border border-brand bg-brand-tint !text-brand-strong hover:bg-brand-soft',
  planned: 'border border-brand-line bg-brand-soft !text-brand-strong hover:border-brand',
  paused: 'border border-dashed border-line-heavy bg-transparent !text-muted opacity-80 hover:opacity-100',
}

/** Where clicking a run takes you: the run list, that run's failure details, or the approval queue. */
function getEntryDestination(entry: CalendarEntry): string | undefined {
  switch (entry.kind) {
    case 'done':
    case 'running':
      return routePaths.runs
    case 'failed':
      return entry.runId ? `${routePaths.errorStates}?${new URLSearchParams({ runId: entry.runId })}` : routePaths.errorStates
    case 'needsYou':
      return routePaths.batchApproval
    default:
      return undefined
  }
}

interface CalendarEntryBlockProps {
  entry: CalendarEntry
  style?: CSSProperties
  className?: string
  /** Selected trigger: planned and paused blocks of it get a teal outline. */
  isSelected?: boolean
  /** Called when a planned or paused block is clicked (past runs open their results instead). */
  onSelectTrigger?: (triggerId: string) => void
}

/**
 * One run on the calendar: the agent's name and a short detail (time, "14 sent", "Off"). Past runs are
 * links to their results; planned and off blocks are buttons that select their trigger.
 */
export function CalendarEntryBlock({ entry, style, className, isSelected, onSelectTrigger }: CalendarEntryBlockProps) {
  const blockClassName = joinClassNames(
    'flex min-w-0 flex-col justify-center gap-0.5 rounded-lg px-2.5 py-1 text-left text-[12px] leading-tight no-underline',
    entryKindClassNames[entry.kind],
    isSelected && 'outline-2 outline-offset-1 outline-teal',
    className,
  )
  const content = (
    <>
      <b className="truncate font-semibold">{entry.title}</b>
      <span className="truncate">{entry.detail}</span>
    </>
  )
  const destination = getEntryDestination(entry)
  if (destination) {
    return (
      <Link to={destination} title={`${entry.title} · ${entry.detail}`} className={blockClassName} style={style}>
        {content}
      </Link>
    )
  }
  return (
    <button type="button" title={`${entry.title} · ${entry.detail}`} onClick={() => onSelectTrigger?.(entry.triggerId)} className={joinClassNames(blockClassName, 'cursor-pointer')} style={style}>
      {content}
    </button>
  )
}
