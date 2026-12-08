import { callBackend, hasRealBackend } from './client'
import { sampleRecordingsBackend } from './sampleBackend/recordings'
import type { RecordedRun, RecordingComparison, RunRecording } from './recordingTypes'
import type { Run } from './types'

/** Recordings of runs: keep a run, play it again with no model call, compare two. */

/** What the run's recording holds (`saved: false` when it has none). */
export function getRunRecording(runId: string): Promise<RunRecording> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleRecordingsBackend.getRunRecording(runId)
  return callBackend('get_run_recording', { runId })
}

/** Runs of the agent that have a recording of their own, newest first. */
export function listRecordedRuns(agentId: string): Promise<RecordedRun[]> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleRecordingsBackend.listRecordedRuns(agentId)
  return callBackend('list_recorded_runs', { agentId })
}

/**
 * Plays a recorded run again: a new run served from the recording, with no model call.
 *
 * @throws BackendError - `not_found` when the run has no recording
 */
export function replayRun(runId: string): Promise<Run> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleRecordingsBackend.replayRun(runId)
  return callBackend('replay_run', { runId })
}

/** Runs the agent again with the same inputs and keeps a recording of that run (it calls the model). */
export function runAgainRecorded(runId: string): Promise<Run> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleRecordingsBackend.runAgainRecorded(runId)
  return callBackend('run_again_recorded', { runId })
}

/** How two recordings differ, step by step. */
export function compareRunRecordings(firstRunId: string, secondRunId: string): Promise<RecordingComparison> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleRecordingsBackend.compareRunRecordings(firstRunId, secondRunId)
  return callBackend('compare_run_recordings', { firstRunId, secondRunId })
}

/** Removes the recording of a run (the run itself stays). */
export function deleteRunRecording(runId: string): Promise<void> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleRecordingsBackend.deleteRunRecording(runId)
  return callBackend('delete_run_recording', { runId })
}
