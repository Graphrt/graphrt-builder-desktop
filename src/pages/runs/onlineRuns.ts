import type { OnlineRun } from '@/api/deployTypes'
import type { RunRecord, RunStatus } from './runRecordTypes'
import { formatDurationMs } from '@/pages/agent-run/runResultSummary'
import { getHost } from '@/host'
import { intlTag, messages } from '@/i18n'
import { formatTokens, formatUsd } from '@/pages/agent-builder/abilities/abilitiesDisplay'

/** Runs filter: everything, only this computer, or only online agents and servers. */
export type RunsPlaceFilter = 'all' | 'local' | 'online'

const placeFilterKeys: readonly RunsPlaceFilter[] = ['all', 'local', 'online']

export const placeFilterOptions: ReadonlyArray<{ key: RunsPlaceFilter; readonly label: string }> = placeFilterKeys.map((key) => ({
  key,
  get label() {
    // Studio has no "this computer": its runs are editor tests and calls of published APIs.
    return getHost().kind === 'web' ? messages().runs.studioPlaces[key] : messages().runs.places[key]
  },
}))

/** Reads `?where=` (from "Open runs" after putting an agent online). */
export function toPlaceFilter(value: string | null): RunsPlaceFilter {
  return value === 'local' || value === 'online' ? value : 'all'
}

const statusByCloudStatus: Record<string, RunStatus> = {
  running: 'running',
  pending: 'running',
  queued: 'running',
  succeeded: 'done',
  success: 'done',
  completed: 'done',
  done: 'done',
  failed: 'failed',
  error: 'failed',
  paused: 'needsYou',
  waiting: 'needsYou',
  aborted: 'stopped',
  cancelled: 'stopped',
  canceled: 'stopped',
}

function formatWhen(isoTime: string | null, now: Date): string {
  if (!isoTime) return '—'
  const started = new Date(isoTime)
  if (Number.isNaN(started.getTime())) return '—'
  const t = messages().runs
  const clock = started.toLocaleTimeString(intlTag(), { hour: '2-digit', minute: '2-digit' })
  const startOfToday = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime()
  if (started.getTime() >= startOfToday) return t.today(clock)
  if (started.getTime() >= startOfToday - 86_400_000) return t.yesterday(clock)
  return `${started.toLocaleDateString(intlTag(), { month: 'short', day: 'numeric' })} ${clock}`
}

function readDurationSeconds(run: OnlineRun['run']): number | null {
  if (!run.startedAt || !run.finishedAt) return null
  const seconds = Math.round((new Date(run.finishedAt).getTime() - new Date(run.startedAt).getTime()) / 1000)
  return seconds >= 0 ? seconds : null
}

function describeDuration(run: OnlineRun['run']): string | null {
  const seconds = readDurationSeconds(run)
  if (seconds === null) return null
  return seconds < 60 ? messages().runs.tookSeconds(seconds) : messages().runs.tookMinutes(Math.round(seconds / 60))
}

/**
 * A run graphrt stopped at its spending limit, in plain words: graphrt says
 * `token budget of 1000 exceeded (2229 used)` or `cost budget of 1000 micro units exceeded (1689 used)`
 * with `error_type: limit_exceeded`. Any other error stays as the server said it.
 *
 * @example
 * describeOnlineError({ error: 'token budget of 1000 exceeded (2229 used)', errorType: 'limit_exceeded' })
 * // "Stopped at its token limit per run: 2,229 tokens used of 1,000"
 */
export function describeOnlineError(run: Pick<OnlineRun['run'], 'error' | 'errorType'>): string | null {
  if (run.error === null) return null
  const t = messages().runs
  // graphrt#194: `the workflow needs env `X`, which the host does not give it (X, Y): <how>`.
  if (run.errorType === 'env_refused') {
    const names = /does not give it \(([^)]+)\)/.exec(run.error)
    return names ? t.settingNotGiven(names[1]) : run.error
  }
  if (run.errorType !== 'limit_exceeded') return run.error
  const tokens = /^token budget of (\d+) exceeded \((\d+) used\)/.exec(run.error)
  if (tokens) return t.stoppedAtTokenLimit(formatTokens(Number(tokens[2])), formatTokens(Number(tokens[1])))
  const money = /^cost budget of (\d+) micro units exceeded \((\d+) used\)/.exec(run.error)
  if (money) return t.stoppedAtMoneyLimit(formatUsd(Number(money[2])), formatUsd(Number(money[1])))
  // graphrt 0.6.5 stops before a call the rest of the budget cannot pay for.
  if (run.error.startsWith("the run's budget does not afford another call")) return t.stoppedBeforeNextCall
  return run.error
}

/**
 * One online run as a Runs row: the agent's name, "Online", and a plain result.
 *
 * @example
 * toOnlineRunRecord({ agentId: 'a1', sourceName: 'Menu chatbot', place: 'Fly.io', run }, new Date())
 */
export function toOnlineRunRecord(onlineRun: OnlineRun, now: Date = new Date()): RunRecord {
  const { run } = onlineRun
  const durationSeconds = readDurationSeconds(run)
  const status = statusByCloudStatus[run.status.toLowerCase()] ?? 'done'
  const t = messages().runs
  const result = describeOnlineError(run) ?? (status === 'running' ? t.runningOnline : status === 'needsYou' ? t.waitingApproval : t.finishedOnline)
  const timing = [formatWhen(run.startedAt, now), describeDuration(run), t.ranOnlineOn(onlineRun.place)].filter(Boolean).join(' · ')
  return {
    id: `online:${onlineRun.place}:${run.id}`,
    agentId: onlineRun.agentId ?? undefined,
    agentName: onlineRun.sourceName,
    // Studio publishes every API to the same place: what matters there is that the API was called.
    startedBy: getHost().kind === 'web' ? messages().runs.studioRow.startedByApi : onlineRun.place,
    when: formatWhen(run.startedAt, now),
    startedAt: run.startedAt ?? undefined,
    duration: durationSeconds === null ? undefined : formatDurationMs(durationSeconds * 1000),
    result,
    status,
    timing,
    steps: [],
    output: result,
    rawLog: [`run ${run.id} · ${run.status}${run.workflow ? ` · workflow ${run.workflow}` : ''}`],
    place: 'online',
  }
}

/** Local and online rows for the place filter, newest first when both are shown. */
export function mergeRunsByPlace(localRecords: RunRecord[], onlineRecords: RunRecord[], filter: RunsPlaceFilter): RunRecord[] {
  if (filter === 'local') return localRecords
  if (filter === 'online') return onlineRecords
  if (onlineRecords.length === 0) return localRecords
  return [...localRecords, ...onlineRecords].sort((left, right) => (right.startedAt ?? '').localeCompare(left.startedAt ?? ''))
}
