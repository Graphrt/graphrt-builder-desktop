import { callBackend, hasRealBackend } from './client'
import { sampleHealBackend } from './sampleBackend/heal'
import type { HealReport } from './healTypes'
import type { Agent } from './types'

/** Mending a failed run: a proposed fix, proved against recordings, for a person to approve. */

/**
 * Looks for a fix of a failed run and proves it against the recordings. Needs the run's recording.
 * Asks the default model for the edit (one to three requests); nothing is saved.
 *
 * @throws BackendError - `not_found` when the run has no recording
 */
export function proposeRunFix(runId: string): Promise<HealReport> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleHealBackend.proposeRunFix(runId)
  return callBackend('propose_run_fix', { runId })
}

/** Approves a proposed fix: the agent gets it as its next version. */
export function applyRunFix(proposalId: string): Promise<Agent> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleHealBackend.applyRunFix(proposalId)
  return callBackend('apply_run_fix', { proposalId })
}

/** Refuses a proposed fix: nothing changes. */
export function rejectRunFix(proposalId: string): Promise<void> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleHealBackend.rejectRunFix(proposalId)
  return callBackend('reject_run_fix', { proposalId })
}
