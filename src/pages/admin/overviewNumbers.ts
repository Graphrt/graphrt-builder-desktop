import type { UsageSummary } from '@/api/usageSummaryTypes'
import type { RunRecord } from '@/pages/runs/runRecordTypes'
import { summarizeRunsToday } from '@/pages/runs/runsOverview'

/** The numbers of the Admin overview. There is no money in it: only runs and tokens. */
export interface AdminOverviewNumbers {
  /** Runs started since the 1st of the month, any result; null while unknown. */
  runsThisMonth: number | null
  /** AI tokens used by those runs; null while unknown. */
  tokensThisMonth: number | null
  /** Runs among them where a model reported token use. */
  runsWithTokens: number
  /** Runs started today that failed (local and online). */
  failedToday: number
  /** The latest failed runs, newest first. */
  latestFailed: RunRecord[]
}

/** How many failed runs the panel lists. */
export const latestFailedRunCount = 5

function startedTime(record: RunRecord): number {
  const time = record.startedAt ? new Date(record.startedAt).getTime() : Number.NaN
  return Number.isNaN(time) ? 0 : time
}

/**
 * Builds the overview from the usage summary and every run the screen could read.
 *
 * @param usage - From `getUsageSummary`, null when not read (UsageSummary | null)
 * @param records - Local and online runs, any status (RunRecord[])
 * @param now - Reference time, for tests (Date)
 */
export function buildAdminOverview(usage: UsageSummary | null, records: readonly RunRecord[], now: Date = new Date()): AdminOverviewNumbers {
  const failed = records.filter((record) => record.status === 'failed')
  return {
    runsThisMonth: usage ? usage.runCount : null,
    tokensThisMonth: usage ? usage.usage.totalTokens : null,
    runsWithTokens: usage?.runsWithUsage ?? 0,
    failedToday: summarizeRunsToday(records, now).failed,
    latestFailed: [...failed].sort((first, second) => startedTime(second) - startedTime(first)).slice(0, latestFailedRunCount),
  }
}
