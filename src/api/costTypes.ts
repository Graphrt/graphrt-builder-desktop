/** What a run costs and where a cheaper model will do. Mirrors `src-tauri/src/cost` (camelCase JSON). */

/** A cost range in whole rupiah, with the middle guess. */
export interface Rupiah {
  low: number
  expected: number
  high: number
}

export interface StepCost {
  step: string
  model: string
  /** How many calls the step makes. */
  calls: number
  cost: Rupiah
}

export interface CostEstimate {
  /** The figure comes from the tokens a recorded run used; false: from the agent's own document (rougher). */
  fromRecording: boolean
  total: Rupiah
  steps: StepCost[]
  /** Steps whose model is a variable: they cannot be priced. */
  notPriced: string[]
  /** The agent calls no model: nothing to pay in model spend. */
  noModelSteps: boolean
}

export interface SavingsCandidate {
  model: string
  /** How many model calls of the recorded run it would answer. */
  calls: number
  testCost: Rupiah
  /** What a run saves if its answers are as good, in whole rupiah. */
  savesPerRun: number
  selected: boolean
  skipped: string | null
}

export interface SavingsPlan {
  runId: string
  /** The provider the candidates are reached through. */
  provider: string
  modelCalls: number
  runCost: Rupiah
  /** What the test costs: at most `limit` at the high end. */
  testCost: Rupiah
  limit: number
  candidates: SavingsCandidate[]
}

export interface StepAdvice {
  step: string
  fromModel: string
  toModel: string | null
  switch: boolean
  summary: string
  savesPerRun: number
}

/** How far the test of one model came. */
export type TrialOutcome = 'finished' | 'stoppedAtStep' | 'approval' | 'helperAgent' | 'otherModel' | 'memoryWrite' | 'failed' | 'couldNotStart' | 'stoppedBeforeEnd'

/** The test of one model: where it stopped and whether its answers were compared. */
export interface ModelTrial {
  model: string
  outcome: TrialOutcome
  /** The title of the step where the test stopped, when it stopped at one. */
  step: string | null
  /** What went wrong, for `failed`, `couldNotStart` and `stoppedBeforeEnd`. */
  message: string | null
  /** For `failed`: that step failed nowhere in the recorded run (false when its events are gone). */
  unlikeRecordedRun: boolean
  /** The tried model answered at least one call before the test ended. */
  answered: boolean
  /** The model answered at least one model step and did not fail, so its answers went to the comparison. */
  compared: boolean
}

export interface SavingsAdvice {
  runId: string
  provider: string
  /** The models whose answers were compared. */
  tried: string[]
  /** How far the test of each model came. */
  models: ModelTrial[]
  steps: StepAdvice[]
  savesPerRun: number
}

/** One step to move to another model. */
export interface StepModelChange {
  step: string
  provider: string
  model: string
}
