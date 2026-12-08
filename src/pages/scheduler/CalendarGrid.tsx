import { useEffect, useRef } from 'react'
import { joinClassNames } from '@/components/ui'
import {
  calendarHourHeight,
  getCalendarHourLabels,
  getDayOfMonth,
  getInitialScrollMinute,
  getWeekdayName,
  layoutDayEntries,
  type CalendarEntry,
} from '@/lib/scheduleCalendar'
import { CalendarEntryBlock } from './CalendarEntryBlock'
import { messages } from '@/i18n'

interface CalendarGridProps {
  /** Dates shown as columns: seven for the week view, one for the day view. */
  dates: string[]
  entries: CalendarEntry[]
  todayIsoDate: string
  /** Minutes since midnight now, in the calendar's zone; draws the "now" line in today's column. */
  nowMinuteOfDay: number
  label: string
  selectedTriggerId: string | null
  onSelectTrigger: (triggerId: string) => void
}

const hourHeightPx = `${calendarHourHeight}px`
const timeColumnClassName = 'w-14 shrink-0'
/** One hairline per hour, drawn with the line token so it follows light and dark. */
const hourLinesBackground = `repeating-linear-gradient(to bottom, transparent 0, transparent ${calendarHourHeight - 1}px, var(--color-line) ${calendarHourHeight - 1}px, var(--color-line) ${calendarHourHeight}px)`

function DayColumnHeader({ isoDate, isToday, isSingleDay }: { isoDate: string; isToday: boolean; isSingleDay: boolean }) {
  return (
    <div
      className={joinClassNames(
        'flex flex-1 flex-col items-center justify-center gap-0.5 border-b-2 text-[12px]',
        !isSingleDay && 'min-w-0 border-l border-l-chip',
        isToday ? 'border-b-teal text-brand-strong' : 'border-b-line text-muted',
      )}
    >
      <span className={isToday ? 'font-semibold' : undefined}>{isToday ? messages().schedule.today : getWeekdayName(isoDate)}</span>
      <b className={joinClassNames('text-[16px] font-semibold', isToday ? 'rounded-full bg-teal/15 px-2 text-brand-strong' : 'text-ink')}>{getDayOfMonth(isoDate)}</b>
    </div>
  )
}

function NowLine({ minuteOfDay }: { minuteOfDay: number }) {
  return (
    <div aria-hidden="true" data-testid="now-line" className="pointer-events-none absolute inset-x-0 z-10 flex items-center" style={{ top: (minuteOfDay / 60) * calendarHourHeight }}>
      <span className="-ml-1 size-2 shrink-0 rounded-full bg-danger" />
      <span className="h-px flex-1 bg-danger" />
    </div>
  )
}

function DayColumn({
  isoDate,
  isToday,
  entries,
  nowMinuteOfDay,
  selectedTriggerId,
  onSelectTrigger,
}: {
  isoDate: string
  isToday: boolean
  entries: CalendarEntry[]
  nowMinuteOfDay: number
  selectedTriggerId: string | null
  onSelectTrigger: (triggerId: string) => void
}) {
  return (
    <div
      data-date={isoDate}
      className={joinClassNames('relative min-w-0 flex-1 border-l border-l-chip', isToday && 'bg-teal/[0.06]')}
      style={{ backgroundImage: hourLinesBackground }}
    >
      {layoutDayEntries(entries).map(({ entry, top, column, columnCount }) => (
        <CalendarEntryBlock
          key={entry.key}
          entry={entry}
          isSelected={entry.triggerId === selectedTriggerId}
          onSelectTrigger={onSelectTrigger}
          className="absolute"
          style={{
            top: top + 3,
            height: 46,
            left: `calc(${(column / columnCount) * 100}% + 3px)`,
            width: `calc(${100 / columnCount}% - 6px)`,
          }}
        />
      ))}
      {isToday && <NowLine minuteOfDay={nowMinuteOfDay} />}
    </div>
  )
}

/**
 * Hour-by-day calendar over the whole day (00:00 to 23:00) that scrolls inside its frame. It opens on the run
 * closest to the current time (or on the "now" line when there are none), draws a red "now" line in today's
 * column and tints that column lightly. The day header stays on top while scrolling.
 */
export function CalendarGrid({ dates, entries, todayIsoDate, nowMinuteOfDay, label, selectedTriggerId, onSelectTrigger }: CalendarGridProps) {
  const scrollerRef = useRef<HTMLDivElement>(null)
  const isTodayVisible = dates.includes(todayIsoDate)
  const hourLabels = getCalendarHourLabels()
  const isSingleDay = dates.length === 1
  const datesKey = dates.join(',')
  const entriesRef = useRef(entries)
  entriesRef.current = entries
  const nowRef = useRef(nowMinuteOfDay)
  nowRef.current = nowMinuteOfDay

  const hasEntries = entries.length > 0

  // Scroll when the visible dates change, and once more when the first runs arrive (they load after the page
  // opens); never on a minute tick or a toggle, which would fight the user's own scrolling.
  useEffect(() => {
    const scroller = scrollerRef.current
    if (!scroller) return
    const targetMinute = getInitialScrollMinute(entriesRef.current, isTodayVisible ? nowRef.current : null)
    scroller.scrollTop = Math.max(0, (targetMinute / 60) * calendarHourHeight - calendarHourHeight * 1.5)
  }, [datesKey, isTodayVisible, hasEntries])

  return (
    <section aria-label={label} className="min-w-0 overflow-hidden rounded-2xl border border-line bg-surface">
      <div ref={scrollerRef} className="max-h-[calc(100vh-14rem)] min-h-[420px] overflow-auto">
        <div style={{ minWidth: isSingleDay ? undefined : 640 }}>
          <div className="sticky top-0 z-20 flex h-14 bg-surface">
            <div className={joinClassNames(timeColumnClassName, 'border-b-2 border-b-line')} />
            {dates.map((isoDate) => (
              <DayColumnHeader key={isoDate} isoDate={isoDate} isToday={isoDate === todayIsoDate} isSingleDay={isSingleDay} />
            ))}
          </div>
          <div className="flex" style={{ height: `calc(${hourHeightPx} * ${hourLabels.length})` }}>
            <div className={joinClassNames(timeColumnClassName, 'relative')}>
              {hourLabels.map(({ hour, label: hourLabel }) => (
                <span key={hour} className="absolute right-2 -translate-y-1/2 text-[11px] text-muted" style={{ top: hour * calendarHourHeight + (hour === 0 ? 8 : 0) }}>
                  {hourLabel}
                </span>
              ))}
            </div>
            {dates.map((isoDate) => (
              <DayColumn
                key={isoDate}
                isoDate={isoDate}
                isToday={isoDate === todayIsoDate}
                entries={entries.filter((entry) => entry.date === isoDate)}
                nowMinuteOfDay={nowMinuteOfDay}
                selectedTriggerId={selectedTriggerId}
                onSelectTrigger={onSelectTrigger}
              />
            ))}
          </div>
        </div>
      </div>
    </section>
  )
}
