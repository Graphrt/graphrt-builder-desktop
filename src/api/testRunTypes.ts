/** The "Test run" of a new agent in the builder chat (backend: `agent_builder::test_run`). */

/** `fixture`: sample data and a fixture model, no cost. `real`: the agent's real reads and models. */
export type TestRunMode = 'fixture' | 'real'

export type TestRunStatus = 'passed' | 'failed' | 'paused' | 'not_run'

export type TestStepState = 'ran' | 'fixture' | 'dry_run' | 'approval_skipped' | 'failed' | 'not_reached' | 'not_used'

export interface TestStepReport {
  id: string
  title: string
  state: TestStepState
  /** Why it failed, for a failed step. */
  note?: string
}

export interface TestOutputField {
  name: string
  text: string
}

/** What a step would have sent; nothing was sent. */
export interface TestWouldSend {
  stepId: string
  title: string
  preview: string
}

export interface TestRunReport {
  mode: TestRunMode
  status: TestRunStatus
  /** The source the example input stands for ("WhatsApp"), when the person named one. */
  inputSource?: string
  output: TestOutputField[]
  steps: TestStepReport[]
  wouldSend: TestWouldSend[]
  /** Why it failed or did not run. */
  error?: string
  /** How many times the builder fixed the agent during the test (at most 2). */
  fixAttempts: number
  fixes: string[]
  /** Model calls made: by the agent's steps (0 on fixtures) and by the builder's fixes. */
  modelCalls: { agent: number; builder: number }
  agentVersion: number
}
