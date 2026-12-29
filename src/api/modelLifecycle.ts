import { callBackend, hasRealBackend } from './client'
import { sampleModelLifecycleBackend } from './sampleBackend/modelLifecycle'
import type { Agent } from './types'

/**
 * Models their vendor shut down or will shut down soon (mirrors `ClosingModel` in
 * `src-tauri/src/agent_graph/closing_models.rs`; the list is `src/lib/modelLifecycle.json`).
 * The backend compares the dates with today, so the screens never read the clock for this.
 */

/** A list price in US dollars per million tokens. */
export interface ModelPrice {
  input: number
  output: number
}

/** Where in a step a model is named. */
export type ClosingModelPlace = 'step' | 'backup' | 'memory' | 'summary'

export interface ClosingStep {
  id: string
  title: string | null
  place: ClosingModelPlace
}

export interface ClosingModel {
  provider: string
  model: string
  /** The first day the vendor no longer serves the model, `YYYY-MM-DD`. */
  closes: string
  /** The model to move to, on the same provider. */
  replacement: string
  /** The vendor still answers the name, with this model and at its price (Gemini). */
  answeredBy: string | null
  /** Today is the closing day or later. */
  closed: boolean
  price: ModelPrice | null
  replacementPrice: ModelPrice | null
  /** The steps that name it (none for the saved default model). */
  steps: ClosingStep[]
}

/** One change of a step's settings (mirrors `model_rules::Fix`). */
export type SettingFix =
  | { fix: 'removeSampling'; setting: string }
  | { fix: 'removeThinkingBudget' }
  | { fix: 'noForcedTool' }
  | { fix: 'setEffort'; key: 'reasoning_effort' | 'effort'; from: string | null; to: string }
  | { fix: 'removeEffort'; key: 'reasoning_effort' | 'effort'; from: string }

/** A setting the switch changes because the new model refuses it, or one a backup model refuses (`backup`). */
export interface SettingChange {
  stepId: string
  stepTitle: string | null
  provider: string
  model: string
  fix: SettingFix
  /** The model is a backup of the step: this computer adjusts the request as it is sent, an online copy cannot. */
  backup: boolean
}

/** A workflow of an imported project that names listed models (the switch cannot change project files). */
export interface ProjectWorkflowClosing {
  workflow: string
  models: ClosingModel[]
}

/** What the agent note shows (mirrors `commands::cost::AgentClosingModels`). */
export interface AgentClosingModels {
  models: ClosingModel[]
  settingChanges: SettingChange[]
  projectWorkflows: ProjectWorkflowClosing[]
}

/** The saved default model when it is on the list, else null. */
export function getDefaultModelClosing(): Promise<ClosingModel | null> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleModelLifecycleBackend.getDefaultModelClosing()
  return callBackend('get_default_model_closing')
}

/** The listed models of the agent's current version, or of `version` (a run's), and what the switch changes. */
export function listClosingModels(agentId: string, version: number | null = null): Promise<AgentClosingModels> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleModelLifecycleBackend.listClosingModels(agentId, version)
  return callBackend('list_closing_models', { agentId, version })
}

/**
 * Moves every listed model of the agent to its replacement as one new version (the old one can be restored).
 *
 * @throws BackendError - `invalid_input` when the agent uses none, `builder_busy` while a chat change runs
 */
export function replaceClosingModels(agentId: string): Promise<Agent> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleModelLifecycleBackend.replaceClosingModels(agentId)
  return callBackend('replace_closing_models', { agentId })
}
