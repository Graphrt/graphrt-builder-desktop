import { getDayOfMonth, getWeekdayName, type CalendarEntry } from '@/lib/scheduleCalendar'
import { formatTimeOfDay } from '@/lib/schedule'
import { CalendarEntryBlock } from './CalendarEntryBlock'
import { ScheduleEmptyState } from './ScheduleEmptyState'
import { messages } from '@/i18n'

interface ScheduleListProps {
  entries: CalendarEntry[]
  todayIsoDate: string
  label: string
  selectedTriggerId: string | null
  onSelectTrigger: (triggerId: string) => void
}

function compareEntriesByTime(first: CalendarEntry, second: CalendarEntry): number {
  return first.date.localeCompare(second.date) || first.hour * 60 + first.minute - (second.hour * 60 + second.minute)
}

/** The week's runs as a chronological list grouped by day (the "List" view), with the same blocks as the calendar. */
export function ScheduleList({ entries, todayIsoDate, label, selectedTriggerId, onSelectTrigger }: ScheduleListProps) {
  const sortedEntries = [...entries].sort(compareEntriesByTime)
  const dates = Array.from(new Set(sortedEntries.map((entry) => entry.date)))
  return (
    <section aria-label={label} className="min-w-0 flex-[999_1_620px] rounded-2xl border border-line bg-surface">
      {sortedEntries.length === 0 ? (
        <ScheduleEmptyState kind="noRuns" />
      ) : (
        <div className="flex flex-col">
          {dates.map((isoDate) => (
            <div key={isoDate} className="border-b border-line last:border-b-0">
              <h3 className="m-0 flex items-baseline gap-2 px-4 pb-1 pt-3 text-[13px] font-semibold text-ink">
                {getWeekdayName(isoDate)} {getDayOfMonth(isoDate)}
                {isoDate === todayIsoDate && <span className="rounded-full bg-teal/15 px-2 py-px text-[11px] font-semibold text-brand-strong">{messages().schedule.today}</span>}
              </h3>
              <ol className="m-0 flex list-none flex-col gap-1.5 px-4 pb-3 pt-1">
                {sortedEntries
                  .filter((entry) => entry.date === isoDate)
                  .map((entry) => (
                    <li key={entry.key} className="flex items-center gap-3">
                      <span className="w-12 shrink-0 text-[12px] tabular-nums text-muted">{formatTimeOfDay(entry.hour, entry.minute)}</span>
                      <CalendarEntryBlock entry={entry} className="h-[46px] flex-auto" isSelected={entry.triggerId === selectedTriggerId} onSelectTrigger={onSelectTrigger} />
                    </li>
                  ))}
              </ol>
            </div>
          ))}
        </div>
      )}
    </section>
  )
}
