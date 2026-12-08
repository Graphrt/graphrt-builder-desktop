/** Recordings of runs. Mirrors `src-tauri/src/recordings` (camelCase JSON). */

/** What a run's recording holds; `saved` is false when the run has none. */
export interface RunRecording {
  runId: string
  saved: boolean
  /** This run is a replay of that run: it made no model call. */
  replayOf: string | null
  modelCalls: number
  toolCalls: number
  stepCalls: number
  /** Models the recording called, `provider/name`. */
  models: string[]
  promptTokens: number
  completionTokens: number
  /** What the recorded calls cost, in millionths of a dollar. */
  costMicros: number
}

/** A run of an agent that has its own recording, to pick as the other side of a comparison. */
export interface RecordedRun {
  runId: string
  agentVersion: number
  startedAt: string
  succeeded: boolean
}

export interface StepChange {
  /** Which call of the step, from 1. */
  call: number
  kind: string
  /** What was sent differently, one line each. */
  sent: string[]
  /** What came back, first run then second run; null when it is the same. */
  answer: [string, string] | null
}

export interface StepComparison {
  /** The step's id; null for calls that belong to no step. */
  step: string | null
  same: boolean
  onlyInFirst: boolean
  onlyInSecond: boolean
  modelsFirst: string[]
  modelsSecond: string[]
  tokensFirst: number
  tokensSecond: number
  changes: StepChange[]
}

export interface RecordingComparison {
  firstRunId: string
  secondRunId: string
  identical: boolean
  steps: StepComparison[]
}
