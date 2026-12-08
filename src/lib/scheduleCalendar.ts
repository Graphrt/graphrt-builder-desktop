import { messages } from '@/i18n'
import { localizedArray, withLocalizedLabels } from '@/i18n/localized'
import { formatTimeOfDay } from '@/lib/schedule'
/**
 * Screen 10 (Scheduler): the calendar's trigger and entry shapes, the rule choices, and helpers to
 * lay a week out on the calendar grid. Triggers and past runs come from the backend (`listTriggers`,
 * `listScheduledRuns`); the browser preview's sample triggers live in the sample backend.
 * Dates are plain "YYYY-MM-DD" strings handled in UTC so the grid never shifts with the machine's time zone.
 */

export type TriggerIconKind = 'schedule' | 'email' | 'webhook'

export interface ScheduleTrigger {
  id: string
  agentName: string
  /** Short name shown inside calendar blocks. */
  shortName: string
  description: string
  iconKind: TriggerIconKind
  isEnabled: boolean
  /** Clock-based recurrence. Event or webhook triggers have none and never appear on the calendar. */
  recurrence?: { hour: number; minute: number; weekdays: number[] }
  /** The raw cron, kept for a tooltip or detail; the card shows `description`. */
  cronExpression?: string
  /** Plain-language next run ("Tomorrow 00:00"); null while the trigger is off or has none. */
  nextRunLabel?: string | null
}

export type RunOutcome = 'done' | 'failed' | 'needsYou' | 'running'

/** A run a schedule started, placed on its trigger's row (see `schedulerViewModel.toPastRuns`). */
export interface PastRun {
  triggerId: string
  runId: string
  date: string
  outcome: RunOutcome
  /** Text under the agent name, e.g. "14 sent". */
  summary: string
}

/** The calendar covers the whole day: rows for 00:00 to 23:00. */
export const calendarFirstHour = 0
export const calendarLastHour = 23
/** Height of one hour row, in pixels. */
export const calendarHourHeight = 56

export const ifMacAsleepOptions: readonly string[] = localizedArray(() => [messages().schedule.runOnceWhenWakes, messages().schedule.skipMissedRun])

/** "Agents running at the same time" choices and the limit each one stores, in the design's order. */
export const concurrencyOptions: ReadonlyArray<{ readonly label: string; maxConcurrentRuns: number }> = withLocalizedLabels(
  [{ maxConcurrentRuns: 2 }, { maxConcurrentRuns: 1 }, { maxConcurrentRuns: 4 }],
  (option) => (option.maxConcurrentRuns === 1 ? '1' : messages().schedule.upTo(option.maxConcurrentRuns)),
)

export type CalendarEntryKind = RunOutcome | 'planned' | 'paused'

export interface CalendarEntry {
  key: string
  date: string
  hour: number
  minute: number
  /** The trigger behind the block, so a click can select it. */
  triggerId: string
  title: string
  detail: string
  kind: CalendarEntryKind
  /** The run behind a past-run block. */
  runId?: string
}

const dayInMilliseconds = 24 * 60 * 60 * 1000
const monthNames: readonly string[] = localizedArray(() => messages().schedule.shortMonths)
const weekdayNames: readonly string[] = localizedArray(() => messages().schedule.shortWeekdays)

function parseIsoDate(isoDate: string): Date {
  return new Date(`${isoDate}T00:00:00Z`)
}

function formatIsoDate(date: Date): string {
  return date.toISOString().slice(0, 10)
}

/**
 * Lists the seven dates (Monday first) of the week `weekOffset` weeks away from `todayIsoDate`.
 *
 * @example
 * getWeekDates('2026-11-18', 0) // ['2026-11-16', ..., '2026-11-22']
 */
export function getWeekDates(todayIsoDate: string, weekOffset: number): string[] {
  const today = parseIsoDate(todayIsoDate)
  const daysSinceMonday = (today.getUTCDay() + 6) % 7
  const mondayTime = today.getTime() - daysSinceMonday * dayInMilliseconds + weekOffset * 7 * dayInMilliseconds
  return Array.from({ length: 7 }, (_, dayIndex) => formatIsoDate(new Date(mondayTime + dayIndex * dayInMilliseconds)))
}

/** "Mon", "Tue" ... for a date. */
export function getWeekdayName(isoDate: string): string {
  return weekdayNames[parseIsoDate(isoDate).getUTCDay()]
}

/** Day of the month as a number. */
export function getDayOfMonth(isoDate: string): number {
  return parseIsoDate(isoDate).getUTCDate()
}

/**
 * Human label for a week, as in the page subtitle: "16 to 22 Nov" or "30 Nov to 6 Dec".
 */
export function formatWeekRange(weekDates: string[]): string {
  const firstDate = parseIsoDate(weekDates[0])
  const lastDate = parseIsoDate(weekDates[weekDates.length - 1])
  const firstMonth = monthNames[firstDate.getUTCMonth()]
  const lastMonth = monthNames[lastDate.getUTCMonth()]
  const firstLabel = firstMonth === lastMonth ? `${firstDate.getUTCDate()}` : `${firstDate.getUTCDate()} ${firstMonth}`
  return messages().schedule.weekRange(firstLabel, `${lastDate.getUTCDate()} ${lastMonth}`)
}

function formatHour(hour: number): string {
  return `${String(hour).padStart(2, '0')}:00`
}

/** Hour labels for the calendar's left column: "00:00" ... "23:00". */
export function getCalendarHourLabels(): Array<{ hour: number; label: string }> {
  const hourCount = calendarLastHour - calendarFirstHour + 1
  return Array.from({ length: hourCount }, (_, index) => {
    const hour = calendarFirstHour + index
    return { hour, label: formatHour(hour) }
  })
}

function buildEntryForDay(trigger: ScheduleTrigger, isoDate: string, todayIsoDate: string, nowMinuteOfDay: number, runs: PastRun[]): CalendarEntry | null {
  const recurrence = trigger.recurrence
  if (!recurrence || !recurrence.weekdays.includes(parseIsoDate(isoDate).getUTCDay())) return null
  const base = { key: `${trigger.id}-${isoDate}`, date: isoDate, hour: recurrence.hour, minute: recurrence.minute, triggerId: trigger.id, title: trigger.shortName }
  const time = formatTimeOfDay(recurrence.hour, recurrence.minute)
  const pastRun = runs.find((run) => run.triggerId === trigger.id && run.date === isoDate)
  if (pastRun) return { ...base, kind: pastRun.outcome, detail: pastRun.summary, runId: pastRun.runId }
  if (!trigger.isEnabled) return { ...base, kind: 'paused', detail: messages().schedule.offBlockDetail(time) }
  const isUpcoming = isoDate > todayIsoDate || (isoDate === todayIsoDate && recurrence.hour * 60 + recurrence.minute > nowMinuteOfDay)
  return isUpcoming ? { ...base, kind: 'planned', detail: time } : null
}

/**
 * Builds the calendar blocks for the given dates: finished runs come from history, runs still to
 * come (later today or on a future day) of enabled triggers show as planned, and disabled
 * triggers show as paused so they never vanish without a reason.
 */
export function buildCalendarEntries(options: {
  dates: string[]
  triggers: ScheduleTrigger[]
  todayIsoDate: string
  /** Minutes since midnight now, in the calendar's zone; later runs today count as planned. */
  nowMinuteOfDay?: number
  runs?: PastRun[]
}): CalendarEntry[] {
  const { dates, triggers, todayIsoDate, nowMinuteOfDay = 24 * 60, runs = [] } = options
  return dates
    .flatMap((isoDate) => triggers.map((trigger) => buildEntryForDay(trigger, isoDate, todayIsoDate, nowMinuteOfDay, runs)))
    .filter((entry): entry is CalendarEntry => entry !== null)
}

/** Height of a run block and the gap under it; blocks closer than this in time are placed side by side. */
export const calendarBlockHeight = 46
const minutesPerBlock = (calendarBlockHeight / calendarHourHeight) * 60

export interface CalendarBlockLayout {
  entry: CalendarEntry
  /** Distance from the top of the day column, in pixels. */
  top: number
  /** Column inside a group of overlapping blocks, 0-based, and how many columns the group has. */
  column: number
  columnCount: number
}

/**
 * Places the blocks of ONE day: vertical position from hour and minute, and side-by-side columns for
 * runs that start too close together to stack (two agents at 09:00 each get half of the width).
 *
 * @param entries - Blocks of a single day (CalendarEntry[])
 * @returns One layout per entry, ordered by time (CalendarBlockLayout[])
 *
 * @example
 * layoutDayEntries([entryAt(9, 0), entryAt(9, 0)]) // columns 0 and 1 of 2, same top
 */
export function layoutDayEntries(entries: CalendarEntry[]): CalendarBlockLayout[] {
  const sorted = [...entries].sort((first, second) => first.hour * 60 + first.minute - (second.hour * 60 + second.minute) || first.key.localeCompare(second.key))
  const layouts: CalendarBlockLayout[] = []
  let group: CalendarBlockLayout[] = []
  let groupEndMinute = -Infinity
  let columnEnds: number[] = []
  const closeGroup = () => {
    for (const item of group) item.columnCount = columnEnds.length
    group = []
    columnEnds = []
  }
  for (const entry of sorted) {
    const startMinute = entry.hour * 60 + entry.minute
    if (startMinute >= groupEndMinute) closeGroup()
    let column = columnEnds.findIndex((end) => end <= startMinute)
    if (column === -1) column = columnEnds.length
    columnEnds[column] = startMinute + minutesPerBlock
    groupEndMinute = Math.max(groupEndMinute, startMinute + minutesPerBlock)
    const layout: CalendarBlockLayout = { entry, top: (startMinute / 60) * calendarHourHeight, column, columnCount: 1 }
    group.push(layout)
    layouts.push(layout)
  }
  closeGroup()
  return layouts
}

/**
 * The minute of the day the calendar should scroll to when it opens: the run closest to the current
 * time of day (so a 00:00 run is not hidden), starting at the earliest run of that stretch of the day, or the
 * current time when there are no runs.
 *
 * @param entries - Blocks currently shown (CalendarEntry[])
 * @param nowMinuteOfDay - Minutes since midnight now, or null when today is not in view (number | null)
 * @returns Minute of the day to bring into view (number)
 */
export function getInitialScrollMinute(entries: CalendarEntry[], nowMinuteOfDay: number | null): number {
  const referenceMinute = nowMinuteOfDay ?? 8 * 60
  const entryMinutes = entries.map((entry) => entry.hour * 60 + entry.minute)
  if (entryMinutes.length === 0) return referenceMinute
  const nearest = entryMinutes.reduce((best, minute) => (Math.abs(minute - referenceMinute) < Math.abs(best - referenceMinute) ? minute : best))
  // Start at the earliest run of the same stretch of the day (up to 3 hours before), so a morning run is not cut off.
  const stretchStart = Math.min(...entryMinutes.filter((minute) => minute >= nearest - 3 * 60 && minute <= nearest))
  // Keep the current time in view as well when it is close enough to share the viewport.
  return nowMinuteOfDay !== null && Math.abs(stretchStart - nowMinuteOfDay) <= 6 * 60 ? Math.min(stretchStart, nowMinuteOfDay) : stretchStart
}
