import { callBackend, hasRealBackend } from './client'
import { sampleRunProvenanceBackend } from './sampleBackend/runProvenance'
import type { RunProvenance } from './runProvenanceTypes'

/**
 * Where the figures of a run's answer come from: the facts a workflow collected (value, file,
 * column, row, query, time) and the figures nobody could source. Read from the run's own events.
 *
 * @param runId - The run (string)
 * @param text - The run's answer, whose figures are looked up (string)
 * @returns The provenance; null when the run collected no facts or the answer holds no such figure
 * @throws BackendError - `not_found` when the run does not exist
 *
 * @example
 * const provenance = await getRunProvenance(runId, answer)
 */
export function getRunProvenance(runId: string, text: string): Promise<RunProvenance | null> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleRunProvenanceBackend.getRunProvenance(runId, text)
  return callBackend('get_run_provenance', { runId, text })
}
