import type { GraphrtEvent, Run, RunStatus, RunTrigger } from '../types'
import { runRecords } from '@/api/sampleBackend/fixtures/runRecords'
import { sampleMapsLeadsVisuals } from '@/api/sampleBackend/fixtures/sampleVisualOutputs'
import type { RunRecord } from '@/pages/runs/runRecordTypes'

/**
 * Seed history for the sample runs backend, built from the Runs screen (20) mock data.
 *
 * Times are placed relative to "now" so that, opened at 13:41:04, the list reads exactly like the
 * mockup (13:40, 09:00, Yesterday 07:00 …). Each seeded run gets a graphrt-like event log: node events
 * per step (with `title` and `detail` for display) and `log` events for the raw runner log.
 */

/** Agent ids of the agents named in the mock run history. */
export const sampleAgentIdsByName: Record<string, string> = {
  'Lead tracker': 'lead-tracker',
  'Maps leads to WhatsApp': 'maps-leads',
  'Catering assistant': 'catering-assistant',
  'Morning email digest': 'morning-digest',
}

interface RunSeedTiming {
  /** "HH:MM:SS" clock time the run started at. */
  startClock: string
  daysAgo: number
  /** Omitted for runs still running or paused. */
  durationSeconds?: number
  aiCostUsd?: number
  /** Numeric run outputs (the run output convention's counters), e.g. `messages_sent`. */
  counters?: Record<string, number>
  /** UI blocks among the outputs (cards, charts, KPI tiles). */
  visuals?: Record<string, unknown>
  trigger: RunTrigger
}

const seedTimingsByRunId: Record<string, RunSeedTiming> = {
  'lead-tracker-1340': { startClock: '13:40:00', daysAgo: 0, trigger: 'manual' },
  'maps-leads-0900': {
    startClock: '09:00:00',
    daysAgo: 0,
    durationSeconds: 47 * 60 + 12,
    aiCostUsd: 0.05,
    counters: { places_found: 15, messages_sent: 11 },
    visuals: sampleMapsLeadsVisuals,
    trigger: 'schedule',
  },
  'catering-assistant-0852': { startClock: '08:52:10', daysAgo: 0, trigger: 'manual' },
  'morning-digest-0700': { startClock: '07:00:00', daysAgo: 0, durationSeconds: 22, aiCostUsd: 0.01, counters: { emails_summarized: 8 }, trigger: 'schedule' },
  'morning-digest-yesterday': { startClock: '07:00:00', daysAgo: 1, durationSeconds: 3, trigger: 'schedule' },
  'maps-leads-test': {
    startClock: '13:03:00',
    daysAgo: 1,
    durationSeconds: 9,
    aiCostUsd: 0.01,
    counters: { places_found: 18, messages_sent: 1 },
    trigger: 'test',
  },
}

/** Clock time "now" stands for in the mockup. */
const mockupNowClock = '13:41:04'
const secondMs = 1000
const dayMs = 24 * 60 * 60 * secondMs

const runStatusByRecordStatus: Record<RunRecord['status'], RunStatus> = {
  running: 'running',
  done: 'succeeded',
  needsYou: 'paused',
  failed: 'failed',
  stopped: 'aborted',
}

function parseClockSeconds(clock: string): number {
  const [hours, minutes, seconds = 0] = clock.split(':').map(Number)
  return hours * 3600 + minutes * 60 + seconds
}

function toNodeId(stepLabel: string): string {
  return stepLabel
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '_')
    .replace(/^_|_$/g, '')
}

export interface SeededRun {
  run: Run
  /** Events with their time, oldest first. */
  events: Array<{ event: GraphrtEvent; createdAt: string }>
}

function buildStepEvents(record: RunRecord, status: RunStatus, startMs: number, endMs: number) {
  const stepGapMs = (endMs - startMs) / (record.steps.length + 1)
  return record.steps.flatMap((step, stepIndex) => {
    const nodeId = toNodeId(step.label)
    const startedAtMs = startMs + stepGapMs * stepIndex + secondMs
    const finishedAtMs = startMs + stepGapMs * (stepIndex + 1)
    const unfinishedType = status === 'failed' ? 'node_failed' : status === 'paused' ? 'node_paused' : 'node_progress'
    const finishType = step.isDone ? 'node_succeeded' : unfinishedType
    return [
      { atMs: startedAtMs, event: { type: 'node_started', node_id: nodeId, title: step.label } },
      { atMs: finishedAtMs, event: { type: finishType, node_id: nodeId, title: step.label, detail: step.detail } },
    ]
  })
}

function buildLogEvents(record: RunRecord, startMs: number, startClock: string) {
  return record.rawLog.map((logLine) => {
    const [lineClock, ...messageWords] = logLine.split(' ')
    const offsetSeconds = parseClockSeconds(lineClock) - parseClockSeconds(startClock)
    return { atMs: startMs + offsetSeconds * secondMs, event: { type: 'log', message: messageWords.join(' ') } }
  })
}

const terminalEventTypeByStatus: Partial<Record<RunStatus, string>> = {
  succeeded: 'run_succeeded',
  failed: 'run_failed',
  paused: 'run_paused',
}

function buildSeededRun(record: RunRecord, nowMs: number): SeededRun {
  const timing = seedTimingsByRunId[record.id]
  const status = runStatusByRecordStatus[record.status]
  const startMs = nowMs - (parseClockSeconds(mockupNowClock) - parseClockSeconds(timing.startClock)) * secondMs - timing.daysAgo * dayMs
  const finishedMs = timing.durationSeconds === undefined ? null : startMs + timing.durationSeconds * secondMs
  const lastEventMs = finishedMs ?? nowMs - secondMs
  const terminalEventType = terminalEventTypeByStatus[status]
  const timedEvents = [
    { atMs: startMs, event: { type: 'run_started' } },
    ...buildStepEvents(record, status, startMs, lastEventMs),
    ...buildLogEvents(record, startMs, timing.startClock),
    ...(terminalEventType ? [{ atMs: lastEventMs, event: { type: terminalEventType } }] : []),
  ].sort((first, second) => first.atMs - second.atMs)

  const pausedStep = record.steps.find((step) => !step.isDone)
  const run: Run = {
    id: record.id,
    agentId: sampleAgentIdsByName[record.agentName] ?? toNodeId(record.agentName),
    agentVersion: 1,
    trigger: timing.trigger,
    status,
    startedAt: new Date(startMs).toISOString(),
    finishedAt: finishedMs === null ? null : new Date(finishedMs).toISOString(),
    outputs: {
      summary: record.result,
      ...timing.counters,
      ...timing.visuals,
      message: record.output,
      ...(timing.aiCostUsd === undefined ? {} : { aiCostUsd: timing.aiCostUsd }),
    },
    errorMessage: status === 'failed' ? record.output : null,
    errorType: null,
    pauseReasons:
      status === 'paused' && pausedStep
        ? [{ node_id: toNodeId(pausedStep.label), kind: 'human_input', data: { question: record.output } }]
        : null,
  }
  return { run, events: timedEvents.map(({ atMs, event }) => ({ event, createdAt: new Date(atMs).toISOString() })) }
}

/** The run id of the sample run that failed on a model its vendor shut down. */
export const closedModelSampleRunId = 'maps-leads-model-closed'

/**
 * A scheduled run of Maps leads whose message step failed because OpenAI shut gpt-4o-mini down, as the desktop
 * backend stores it (`error_type: model_closed` and `closed_model`, see `engine/driver.rs`).
 */
function buildClosedModelRun(nowMs: number): SeededRun {
  const startMs = nowMs - 2 * dayMs
  const said = 'The model `gpt-4o-mini` does not exist or you do not have access to it.'
  const error = `OpenAI shut down the model gpt-4o-mini on 14 January 2027, so this step can no longer run. Open the agent and switch its steps to gpt-5.4-mini. OpenAI said: ${said}`
  const closedModel = { provider: 'openai', model: 'gpt-4o-mini', closes: '2027-01-14', replacement: 'gpt-5.4-mini', providerMessage: said }
  const timed: Array<{ atMs: number; event: GraphrtEvent }> = [
    { atMs: startMs, event: { type: 'run_started' } },
    { atMs: startMs + secondMs, event: { type: 'node_started', node_id: 'search_maps', title: 'Search Google Maps' } },
    { atMs: startMs + 2 * secondMs, event: { type: 'node_succeeded', node_id: 'search_maps', title: 'Search Google Maps', detail: '15 places' } },
    { atMs: startMs + 3 * secondMs, event: { type: 'node_started', node_id: 'write_message', title: 'Write a short message' } },
    { atMs: startMs + 4 * secondMs, event: { type: 'node_failed', node_id: 'write_message', title: 'Write a short message', error, error_type: 'model_closed', closed_model: closedModel, handled: false } },
    { atMs: startMs + 4 * secondMs, event: { type: 'run_failed', error, error_type: 'model_closed', closed_model: closedModel } },
  ]
  const run: Run = {
    id: closedModelSampleRunId,
    agentId: 'maps-leads',
    agentVersion: 7,
    trigger: 'schedule',
    status: 'failed',
    startedAt: new Date(startMs).toISOString(),
    finishedAt: new Date(startMs + 4 * secondMs).toISOString(),
    outputs: null,
    errorMessage: error,
    errorType: 'model_closed',
    pauseReasons: null,
  }
  return { run, events: timed.map(({ atMs, event }) => ({ event, createdAt: new Date(atMs).toISOString() })) }
}

/**
 * The day the preview pretends it is (`localStorage['graphrt.sample.today']`, `YYYY-MM-DD`), set only to look at a
 * later day. Never the real date, so the seeded history stays the same whatever day the tests run.
 */
function pretendedSampleDay(): string | null {
  const day = typeof localStorage === 'undefined' ? null : localStorage.getItem('graphrt.sample.today')
  return day && /^\d{4}-\d{2}-\d{2}$/.test(day) ? day : null
}

/** The Runs screen history as backend runs with event logs, anchored at `nowMs`. */
export function buildSeededRuns(nowMs: number): SeededRun[] {
  const seeded = runRecords.map((record) => buildSeededRun(record, nowMs))
  // On a pretended day after OpenAI shut gpt-4o-mini down, the scheduled Maps leads run failed on it.
  const day = pretendedSampleDay()
  return day !== null && day >= '2027-01-14' ? [...seeded, buildClosedModelRun(nowMs)] : seeded
}
