import { callBackend, hasRealBackend } from './client'
import { sampleCostBackend } from './sampleBackend/cost'
import type { CostEstimate, SavingsAdvice, SavingsPlan, StepModelChange } from './costTypes'
import type { Agent } from './types'

/** What a run costs before it runs, and where a cheaper model will do (prices come from the Graphrt router). */

/**
 * What one run of the agent is expected to cost in rupiah: from the tokens of `runId` when that run
 * has a recording, else from the agent's own document (rougher).
 *
 * @throws BackendError - `model` when the router cannot be reached or says no
 */
export function estimateAgentCost(agentId: string, runId: string | null = null): Promise<CostEstimate> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleCostBackend.estimateAgentCost(agentId, runId)
  return callBackend('estimate_agent_cost', { agentId, runId, model: null })
}

/** The cheaper models worth trying on a recorded run, and what trying them costs. Nothing runs. */
export function getSavingsPlan(runId: string): Promise<SavingsPlan> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleCostBackend.getSavingsPlan(runId)
  return callBackend('get_savings_plan', { runId })
}

/** Tries the recorded run on the chosen models and says which steps to move. This spends what the plan said. */
export function tryCheaperModels(runId: string, models: string[]): Promise<SavingsAdvice> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleCostBackend.tryCheaperModels(runId, models)
  return callBackend('try_cheaper_models', { runId, models })
}

/** Moves steps of the agent to the models the advice named, as a new version of the agent. */
export function applyModelChanges(agentId: string, changes: StepModelChange[]): Promise<Agent> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleCostBackend.applyModelChanges(agentId, changes)
  return callBackend('apply_model_changes', { agentId, changes })
}
