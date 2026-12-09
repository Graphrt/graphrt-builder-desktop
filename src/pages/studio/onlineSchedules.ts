import type { OnlineSchedule } from '@/api/deployTypes'
import type { FlowInput } from '@/api/types'
import { parseRunInputValues, type RunInputValues } from '@/pages/agent-run/runInputValues'
import { buildCronExpression, parseTimeOfDay, type ScheduleFrequency } from '@/lib/schedule'

/** The most schedules one published agent may have (graphrt's own limit). */
export const maxOnlineSchedules = 20

/** What the person picks for one time the agent runs by itself. */
export interface ScheduleDraft {
  frequency: Exclude<ScheduleFrequency, 'manual'>
  /** "HH:MM" of a time input. */
  time: string
  /** Weekdays of "Custom" (0 is Sunday). */
  customWeekdays: number[]
  timeZone: string
}

export const defaultScheduleDraft: ScheduleDraft = { frequency: 'weekdays', time: '09:00', customWeekdays: [1, 3, 5], timeZone: 'Asia/Jakarta' }

/** `weekdays-0900`: a name from what the person picked, apart from the names in use (`weekdays-0900-2`). */
export function nameForSchedule(draft: ScheduleDraft, taken: readonly string[]): string {
  const base = `${draft.frequency}-${draft.time.replace(':', '')}`
  if (!taken.includes(base)) return base
  let counter = 2
  while (taken.includes(`${base}-${counter}`)) counter += 1
  return `${base}-${counter}`
}

/** Why the draft cannot be added (a sentence for the person), or null when it can. */
export function scheduleDraftProblem(draft: ScheduleDraft, inputs: FlowInput[], values: RunInputValues, existing: readonly OnlineSchedule[], texts: { pickATime: string; tooMany: string }): string | null {
  if (existing.length >= maxOnlineSchedules) return texts.tooMany
  if (parseTimeOfDay(draft.time) === null || buildCronExpression({ frequency: draft.frequency, time: draft.time, customWeekdays: draft.customWeekdays }) === null) return texts.pickATime
  const parsed = parseRunInputValues(inputs, values)
  return parsed.problems.length > 0 ? parsed.problems.join(' ') : null
}

/**
 * The schedule to add for the draft, or null when it is not complete.
 *
 * @param inputs - The agent's own inputs, with the values the person gave for every run
 */
export function scheduleFromDraft(draft: ScheduleDraft, inputs: FlowInput[], values: RunInputValues, existing: readonly OnlineSchedule[]): OnlineSchedule | null {
  const cron = buildCronExpression({ frequency: draft.frequency, time: draft.time, customWeekdays: draft.customWeekdays })
  if (!cron) return null
  const parsed = parseRunInputValues(inputs, values)
  if (parsed.problems.length > 0) return null
  return { name: nameForSchedule(draft, existing.map((schedule) => schedule.name)), cron, timezone: draft.timeZone, inputs: parsed.inputs }
}
