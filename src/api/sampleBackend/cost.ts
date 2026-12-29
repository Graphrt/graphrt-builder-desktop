import { BackendError } from '../client'
import type { CostEstimate, SavingsAdvice, SavingsPlan, StepModelChange } from '../costTypes'
import type { Agent } from '../types'
import { respondWith } from './sampleResponse'
import { sampleAgentsBackend } from './agents'
import { sampleRunHasRecording } from './recordings'

/** Cost estimate and savings advice for the browser preview and tests (the prices of a router, made up). */

const span = (low: number, expected: number, high: number) => ({ low, expected, high })

export const sampleCostBackend = {
  estimateAgentCost: (_agentId: string, runId: string | null): Promise<CostEstimate> =>
    respondWith(() => {
      const fromRecording = runId !== null && sampleRunHasRecording(runId)
      return {
        fromRecording,
        total: fromRecording ? span(280, 420, 640) : span(150, 480, 1900),
        steps: [{ step: 'write_message', model: 'gpt-5.4', calls: fromRecording ? 11 : 1, cost: fromRecording ? span(250, 380, 600) : span(120, 450, 1800) }],
        notPriced: [],
        noModelSteps: false,
      }
    }),
  getSavingsPlan: (runId: string): Promise<SavingsPlan> =>
    respondWith(() => {
      if (!sampleRunHasRecording(runId)) throw new BackendError('not_found', `a recording of run ${runId} was not found`)
      return {
        runId,
        provider: 'openai',
        modelCalls: 11,
        runCost: span(280, 420, 640),
        testCost: span(8, 15, 40),
        limit: 5000,
        candidates: [
          { model: 'gpt-4o-mini', calls: 11, testCost: span(3, 6, 15), savesPerRun: 330, selected: true, skipped: null },
          { model: 'gpt-5.4-mini', calls: 11, testCost: span(5, 9, 25), savesPerRun: 250, selected: true, skipped: null },
          { model: 'gpt-5.4-nano', calls: 11, testCost: span(1, 3, 8), savesPerRun: 380, selected: false, skipped: 'over the limit of the test' },
        ],
      }
    }),
  tryCheaperModels: (runId: string, models: string[], consent: boolean): Promise<SavingsAdvice> =>
    respondWith(() => {
      if (!consent) throw new BackendError('invalid_input', 'trying cheaper models runs the agent again and sends its answers to the Graphrt router: agree to it first')
      return {
      runId,
      provider: 'openai',
      tried: models,
      models: models.map((model) => ({ model, outcome: 'finished' as const, step: null, message: null, unlikeRecordedRun: false, answered: true, compared: true })),
      steps: [
        { step: 'write_message', fromModel: 'gpt-5.4', toModel: models[0] ?? 'gpt-4o-mini', switch: true, summary: `move write_message from gpt-5.4 to ${models[0] ?? 'gpt-4o-mini'}: saves Rp 330 per run, same quality on the recorded run`, savesPerRun: 330 },
        { step: 'search_summary', fromModel: 'gpt-5.4', toModel: null, switch: false, summary: 'keep search_summary on gpt-5.4: the answers could not be proven the same', savesPerRun: 0 },
      ],
      savesPerRun: 330,
      }
    }),
  applyModelChanges: (agentId: string, _changes: StepModelChange[]): Promise<Agent> => sampleAgentsBackend.getAgent(agentId),
}
