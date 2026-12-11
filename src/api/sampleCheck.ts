import { callBackend, hasRealBackend } from './client'

/** One input file of a run and what becomes of it in the test. */
export interface SampleFile {
  input: string
  name: string
  /** Reduced to the columns the workflow keeps and a few rows (no consent needed); false: copied whole. */
  reduced: boolean
}

/** What "Check the agent with sample data" would write for a run. */
export interface SamplePlan {
  agentId: string
  files: SampleFile[]
  /** A copy of the person's data would be kept in the project folder: they must agree first. */
  needsConsent: boolean
  evalPath: string
}

export interface SampleWritten {
  paths: string[]
}

/**
 * What a test written from this run would keep in the agent's project folder. Null where the backend cannot say
 * (the sample backend, an agent that is one document, a run that did not succeed): the button is then not offered.
 */
export async function planSampleCheck(runId: string): Promise<SamplePlan | null> {
  if (!hasRealBackend()) return null
  try {
    return await callBackend<SamplePlan>('plan_sample_check', { runId })
  } catch (error) {
    console.info(`No sample check for run ${runId}`, error)
    return null
  }
}

/** Writes the test of a succeeded run into the project folder; a whole copy of the data needs `consent`. */
export function writeSampleCheck(runId: string, consent: boolean): Promise<SampleWritten> {
  return callBackend('write_sample_check', { runId, consent })
}
// proof: a frontend-only change skips the fixtures job (never merged)
