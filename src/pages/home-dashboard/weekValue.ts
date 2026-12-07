import type { Run } from '@/api/types'
import { formatCounterLabel, formatCounterValue, pickHeadlineCounter } from '@/pages/agent-run/runCounters'
import { sumRunCounters } from './monthlyUsage'
import { messages } from '@/i18n'

/** The "Last 7 days" value strip on Home (09): what the agents did, how often it worked, and an estimate of time saved. */

export const weekWindowDays = 7
export const defaultMinutesPerRun = 10
/** Choices offered for "minutes of work one run replaces". */
export const minutesPerRunChoices: readonly number[] = [5, 10, 15, 30, 60]
export const minutesPerRunStorageKey = 'graphrt.minutesPerRun'

export interface WeekValue {
  succeededCount: number
  failedCount: number
  /** Percent of finished runs that succeeded, null when none finished. */
  successPercent: number | null
  /** Estimated minutes of manual work the successful runs replaced. */
  savedMinutes: number
  /** What the agents did most ("47" and "Messages sent"), null when no run reported a counter. */
  topResult: { value: string; label: string } | null
}

/**
 * Numbers of the strip: runs that started in the last 7 days.
 * Time saved is an estimate: successful runs times the minutes the user says one run replaces.
 *
 * @param runs - Recent runs (Run[])
 * @param minutesPerRun - Minutes of manual work one successful run replaces (number)
 * @param now - Reference time (Date)
 *
 * @example
 * buildWeekValue(runs, 10, new Date()).savedMinutes // 120 for 12 successful runs
 */
export function buildWeekValue(runs: Run[], minutesPerRun: number, now: Date = new Date()): WeekValue {
  const windowStart = now.getTime() - weekWindowDays * 24 * 60 * 60 * 1000
  const weekRuns = runs.filter((run) => new Date(run.startedAt).getTime() >= windowStart)
  const succeeded = weekRuns.filter((run) => run.status === 'succeeded')
  const failedCount = weekRuns.filter((run) => run.status === 'failed').length
  const finishedCount = succeeded.length + failedCount
  const top = pickHeadlineCounter(sumRunCounters(succeeded).filter((counter) => counter.value > 0))
  return {
    succeededCount: succeeded.length,
    failedCount,
    successPercent: finishedCount === 0 ? null : Math.round((succeeded.length / finishedCount) * 100),
    savedMinutes: succeeded.length * minutesPerRun,
    topResult: top ? { value: formatCounterValue(top.name, Math.round(top.value)), label: formatCounterLabel(top.name) } : null,
  }
}

/**
 * "2 h 30 min", "45 min" or "0 min".
 *
 * @param minutes - Whole minutes (number)
 */
export function formatSavedTime(minutes: number): string {
  const t = messages().home
  const hours = Math.floor(minutes / 60)
  const rest = minutes % 60
  if (hours === 0) return t.savedMinutesOnly(rest)
  return rest === 0 ? t.savedHoursOnly(hours) : t.savedHoursAndMinutes(hours, rest)
}

/** The saved choice, or the default when nothing valid is stored. Storage can be unavailable. */
export function readMinutesPerRun(): number {
  try {
    const stored = Number(globalThis.localStorage?.getItem(minutesPerRunStorageKey))
    return minutesPerRunChoices.includes(stored) ? stored : defaultMinutesPerRun
  } catch {
    return defaultMinutesPerRun
  }
}

export function saveMinutesPerRun(minutes: number): void {
  try {
    globalThis.localStorage?.setItem(minutesPerRunStorageKey, String(minutes))
  } catch {
    // The choice just is not remembered.
  }
}
