/** Mending a failed run. Mirrors `src-tauri/src/heal` (camelCase JSON). */

export interface FailedStep {
  step: string
  message: string
}

export interface ProvedAgainst {
  runId: string
  /** The run that failed (it now finishes), or an earlier good run (it still finishes). */
  isTheFailedRun: boolean
}

export type HealReport =
  /** The agent finishes against the recording: a failure that came and went. */
  | { status: 'nothingToMend' }
  /** The recording lacks calls the agent asks for, so the failure cannot be played again here. */
  | { status: 'cannotReplay'; detail: string }
  /** No edit of the agent fixes this failure. */
  | { status: 'notMendable'; failed: FailedStep; why: string }
  /** No proposal passed the recorded runs. */
  | { status: 'gaveUp'; failed: FailedStep; tried: number; why: string }
  /** A proposal that finishes every recorded run; it waits for the person. */
  | {
      status: 'proposal'
      proposalId: string
      failed: FailedStep
      cause: string
      explanation: string
      /** The change as a unified diff. */
      diff: string
      /** Steps the change touches. */
      steps: string[]
      provedAgainst: ProvedAgainst[]
    }
