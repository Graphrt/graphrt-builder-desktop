import { BackendError } from '../client'
import type { RecordedRun, RecordingComparison, RunRecording } from '../recordingTypes'
import type { Run } from '../types'
import { respondWith } from './sampleResponse'
import { sampleRunsBackend } from './runs'

/**
 * Recordings for the browser preview and tests, kept in memory. Two finished runs of the sample
 * agent "Maps leads to WhatsApp" and the failed run of "Morning email digest" have one, as if
 * recording had been on; a replay starts a new sample run.
 */

const recordedRunIds = ['maps-leads-0900', 'maps-leads-test', 'morning-digest-yesterday']
let savedRunIds = new Set(recordedRunIds)
const replaysBySourceId = new Map<string, string>()

/** Puts the recordings back to the seeded ones (use in test `beforeEach`). */
export function resetSampleRecordings(): void {
  savedRunIds = new Set(recordedRunIds)
  replaysBySourceId.clear()
}

/** Whether a sample run has a recording (the sample heal and savings answer only for those). */
export function sampleRunHasRecording(runId: string): boolean {
  return savedRunIds.has(runId)
}

function describe(runId: string): RunRecording {
  const replayOf = [...replaysBySourceId.entries()].find(([, replayId]) => replayId === runId)?.[0] ?? null
  if (!savedRunIds.has(runId)) {
    return { runId, saved: false, replayOf, modelCalls: 0, toolCalls: 0, stepCalls: 0, models: [], promptTokens: 0, completionTokens: 0, costMicros: 0 }
  }
  return {
    runId,
    saved: true,
    replayOf: null,
    modelCalls: runId === 'morning-digest-yesterday' ? 2 : 11,
    toolCalls: runId === 'morning-digest-yesterday' ? 1 : 15,
    stepCalls: 3,
    models: ['openai/gpt-5.4'],
    promptTokens: runId === 'morning-digest-yesterday' ? 2200 : 9400,
    completionTokens: runId === 'morning-digest-yesterday' ? 300 : 1100,
    costMicros: runId === 'morning-digest-yesterday' ? 21000 : 76000,
  }
}

export const sampleRecordingsBackend = {
  getRunRecording: (runId: string): Promise<RunRecording> => respondWith(() => describe(runId)),
  listRecordedRuns: (agentId: string): Promise<RecordedRun[]> =>
    respondWith(() =>
      agentId === 'maps-leads'
        ? [
            { runId: 'maps-leads-0900', agentVersion: 1, startedAt: new Date(Date.now() - 3 * 3600_000).toISOString(), succeeded: true },
            { runId: 'maps-leads-test', agentVersion: 1, startedAt: new Date(Date.now() - 26 * 3600_000).toISOString(), succeeded: true },
          ]
        : [],
    ),
  replayRun: async (runId: string): Promise<Run> => {
    if (!savedRunIds.has(runId)) throw new BackendError('not_found', `a recording of run ${runId} was not found`)
    const agentId = runId.startsWith('morning-digest') ? 'morning-digest' : 'maps-leads'
    const run = await sampleRunsBackend.startRun(agentId, 'manual', {})
    replaysBySourceId.set(runId, run.id)
    return run
  },
  runAgainRecorded: async (runId: string): Promise<Run> => {
    const agentId = runId.startsWith('morning-digest') ? 'morning-digest' : 'maps-leads'
    const run = await sampleRunsBackend.startRun(agentId, 'manual', {})
    savedRunIds.add(run.id)
    return run
  },
  compareRunRecordings: (firstRunId: string, secondRunId: string): Promise<RecordingComparison> =>
    respondWith(() => {
      for (const runId of [firstRunId, secondRunId]) {
        if (!savedRunIds.has(runId)) throw new BackendError('not_found', `a recording of run ${runId} was not found`)
      }
      const identical = firstRunId === secondRunId
      return {
        firstRunId,
        secondRunId,
        identical,
        steps: [
          { step: 'search_places', same: true, onlyInFirst: false, onlyInSecond: false, modelsFirst: [], modelsSecond: [], tokensFirst: 0, tokensSecond: 0, changes: [] },
          {
            step: 'write_message',
            same: identical,
            onlyInFirst: false,
            onlyInSecond: false,
            modelsFirst: ['openai/gpt-5.4'],
            modelsSecond: ['openai/gpt-5.4'],
            tokensFirst: 4100,
            tokensSecond: 3900,
            changes: identical
              ? []
              : [{ call: 2, kind: 'model', sent: ['messages[1].content: A "Warung Bu Sari", B "Kopi Tuku"'], answer: ['Halo Warung Bu Sari, kami bantu catering Anda.', 'Halo Kopi Tuku, kami bantu catering Anda.'] }],
          },
        ],
      }
    }),
  deleteRunRecording: (runId: string): Promise<void> =>
    respondWith(() => {
      savedRunIds.delete(runId)
    }),
}
