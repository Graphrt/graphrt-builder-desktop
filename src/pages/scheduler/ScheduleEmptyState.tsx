import { StrokeIcon } from '@/components/ui'
import { messages } from '@/i18n'
import { NewTriggerAction } from './ScheduleToolbar'

interface ScheduleEmptyStateProps {
  /** "noTriggers": nothing to schedule yet. "noRuns": triggers exist but none has a run in view. */
  kind: 'noTriggers' | 'noRuns'
  /** What the view shows, for the "no runs" title: the week or one day. */
  scope?: 'week' | 'day'
  /** True inside the calendar frame, where it is a slim notice instead of a centred card. */
  compact?: boolean
}

/** Tells why the calendar is empty and offers "New trigger" so the next step is one click away. */
export function ScheduleEmptyState({ kind, scope = 'week', compact = false }: ScheduleEmptyStateProps) {
  const t = messages().schedule
  const title = kind === 'noTriggers' ? t.noTriggersYet : scope === 'day' ? t.noRunsThisDay : t.noRunsThisWeek
  const hint = kind === 'noTriggers' ? t.noTriggersYetHint : t.noRunsThisWeekHint
  if (compact) {
    return (
      <div role="status" className="flex flex-wrap items-center justify-between gap-3 border-b border-line bg-subtle px-4 py-3">
        <div className="flex min-w-0 flex-col gap-0.5">
          <span className="text-[14px] font-semibold text-ink">{title}</span>
          <span className="text-[13px] text-body">{hint}</span>
        </div>
        <NewTriggerAction />
      </div>
    )
  }
  return (
    <div role="status" className="flex flex-col items-center justify-center gap-3 px-6 py-16 text-center">
      <span className="flex size-12 items-center justify-center rounded-full bg-brand-soft text-brand-strong">
        <StrokeIcon size={22}>
          <rect x="4" y="5" width="16" height="15" rx="2" />
          <path d="M4 10h16M9 3v4M15 3v4" />
        </StrokeIcon>
      </span>
      <h2 className="m-0 text-[18px] font-semibold text-ink">{title}</h2>
      <p className="m-0 max-w-[360px] text-[14px] text-body">{hint}</p>
      <NewTriggerAction />
    </div>
  )
}
