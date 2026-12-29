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

/** One change of a step's settings, or one only said (mirrors `model_rules::Fix`). */
export type SettingFix =
  | { fix: 'removeSampling'; setting: string }
  | { fix: 'removeThinkingBudget' }
  | { fix: 'removeThinkingOff' }
  | { fix: 'noForcedTool' }
  /** `tools`: set to none because the step sends tools. */
  | { fix: 'setEffort'; key: 'reasoning_effort' | 'effort'; from: string | null; to: string; tools: boolean }
  | { fix: 'removeEffort'; key: 'reasoning_effort' | 'effort'; from: string }
  /** The new model refuses a prompt that ends with an Assistant message: the step stays on its model. */
  | { fix: 'endsWithAssistant' }
  /** The new model thinks by default, and its thinking counts in the step's output limit, which stays. */
  | { fix: 'thinkingCountsInMaxTokens'; max_tokens: number }
  /** Thinking is turned off. `tools`: because the step sends tools; else the old model was the new one without thinking. */
  | { fix: 'turnThinkingOff'; tools: boolean }
  /** The model takes no JSON schema: this computer asks for JSON with the schema in the prompt, an online copy cannot. */
  | { fix: 'jsonSchemaAsJsonObject' }
  /** A backup moved from the model's mode without thinking now thinks (only said). */
  | { fix: 'backupThinks' }

/** A setting the switch changes because the new model refuses it, one a backup model refuses, or one it only says. */
export interface SettingChange {
  stepId: string
  stepTitle: string | null
  /** Where in the step the model is named: a backup is only told, this computer adjusts it as it is sent. */
  place: ClosingModelPlace
  provider: string
  model: string
  fix: SettingFix
}

/** A workflow of an imported project that names listed models (the switch cannot change project files). */
export interface ProjectWorkflowClosing {
  workflow: string
  models: ClosingModel[]
}

/** The files of an imported project the person has to change (mirrors `commands::cost::ProjectFiles`). */
export interface ProjectFiles {
  /** The person lets the app write the folder: the switch writes the main workflow there too. */
  writesFolder: boolean
  /** The main workflow, relative to the project folder. */
  mainFile: string
  /** `graphrt.yaml` sets this closing model (`provider/name`) for every AI step. */
  configModel: string | null
  /** The main file in the folder still names a listed model (absent in answers of older backends). */
  mainFileClosing?: boolean
}

/** A helper agent this agent asks that uses listed models. */
export interface HelperClosing {
  agentId: string
  name: string
  models: ClosingModel[]
}

/** What the agent note shows (mirrors `commands::cost::AgentClosingModels`). */
export interface AgentClosingModels {
  models: ClosingModel[]
  settingChanges: SettingChange[]
  projectWorkflows: ProjectWorkflowClosing[]
  /** For an imported project. Absent in answers of older backends. */
  project?: ProjectFiles | null
  helpers?: HelperClosing[]
  /** The switch would move at least one model; false when every listed step stays on its model. */
  canSwitch?: boolean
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
