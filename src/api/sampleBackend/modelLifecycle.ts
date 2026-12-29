import modelLifecycle from '@/lib/modelLifecycle.json'
import { BackendError } from '../client'
import type { AgentClosingModels, ClosingModel, ClosingStep, ModelPrice } from '../modelLifecycle'
import type { Agent } from '../types'
import { readSampleDefaultModel } from './credentials'
import { listStoredVersions, readStoredAgent, replaceStoredModels } from './sampleAgentStore'
import { respondWith } from './sampleResponse'

/**
 * The sample of `list_closing_models`, `get_default_model_closing` and `replace_closing_models` for the browser
 * preview: the same list as the backend (`src/lib/modelLifecycle.json`), read from the sample agents' documents.
 * The preview's "today" is the real date, or `localStorage['graphrt.sample.today']` (`YYYY-MM-DD`) to look at a
 * later day.
 */

const todayOverrideKey = 'graphrt.sample.today'

function sampleToday(): string {
  const override = typeof localStorage === 'undefined' ? null : localStorage.getItem(todayOverrideKey)
  if (override && /^\d{4}-\d{2}-\d{2}$/.test(override)) return override
  return new Date().toISOString().slice(0, 10)
}

/** A few list prices of `src-tauri/src/engine/prices.rs`, enough for the preview's models. */
const samplePrices: Record<string, ModelPrice> = {
  'openai/gpt-4o-mini': { input: 0.15, output: 0.6 },
  'openai/gpt-4o': { input: 2.5, output: 10 },
  'openai/gpt-4.1': { input: 2, output: 8 },
  'openai/gpt-4.1-mini': { input: 0.4, output: 1.6 },
  'openai/gpt-5.4-mini': { input: 0.75, output: 4.5 },
  'openai/gpt-5.4': { input: 2.5, output: 15 },
  'openai/gpt-6-luna': { input: 0.1, output: 0.5 },
  'gemini/gemini-3.5-flash-lite': { input: 0.3, output: 2.5 },
  'gemini/gemini-3.8-flash': { input: 1.5, output: 7.5 },
}

function priceOf(provider: string, model: string): ModelPrice | null {
  return samplePrices[`${provider}/${model}`] ?? null
}

interface Closing {
  closes: string
  replacement: string
  answeredBy: string | null
}

function findClosing(provider: string, model: string): Closing | null {
  const name = model.trim().toLowerCase()
  const entry = modelLifecycle.closing.find((candidate) => candidate.provider === provider && candidate.names.some((listed) => listed === name))
  if (!entry) return null
  const recommended = (modelLifecycle.recommended as Record<string, string>)[provider]
  const replacement = 'replacement' in entry && entry.replacement ? entry.replacement : recommended
  if (!replacement) return null
  return { closes: entry.closes, replacement, answeredBy: 'answeredBy' in entry && entry.answeredBy ? entry.answeredBy : null }
}

function toClosingModel(provider: string, model: string, steps: ClosingStep[]): ClosingModel | null {
  const closing = findClosing(provider, model)
  if (!closing) return null
  return {
    provider,
    model,
    closes: closing.closes,
    replacement: closing.replacement,
    answeredBy: closing.answeredBy,
    closed: sampleToday() >= closing.closes,
    price: priceOf(provider, closing.answeredBy ?? model),
    replacementPrice: priceOf(provider, closing.replacement),
    steps,
  }
}

const nodePattern = /^ {4}- id: (\S+)\n((?: {6}.*\n?)*)/gm
const modelPattern = /model: \{ provider: ([\w-]+), name: ([\w.-]+)/
const titlePattern = /title: "((?:[^"\\]|\\.)*)"/

/** The listed models of a sample document (the preview writes one model line per model step). */
function closingModelsOf(flowYaml: string): ClosingModel[] {
  const found: ClosingModel[] = []
  for (const [, nodeId, body] of flowYaml.matchAll(nodePattern)) {
    const model = modelPattern.exec(body)
    if (!model) continue
    const [, provider, name] = model
    const title = titlePattern.exec(body)?.[1] ?? null
    const step: ClosingStep = { id: nodeId, title: title ? (JSON.parse(`"${title}"`) as string) : null, place: 'step' }
    const known = found.find((candidate) => candidate.provider === provider && candidate.model === name)
    if (known) {
      known.steps.push(step)
      continue
    }
    const closingModel = toClosingModel(provider, name, [step])
    if (closingModel) found.push(closingModel)
  }
  return found
}

function listClosingModels(agentId: string, version: number | null): AgentClosingModels {
  const agent = readStoredAgent(agentId)
  const flowYaml = version === null || version === agent.currentVersion ? agent.flowYaml : listStoredVersions(agentId).find((candidate) => candidate.version === version)?.flowYaml
  // The preview's model steps carry no settings a new model could refuse.
  return { models: flowYaml ? closingModelsOf(flowYaml) : [], settingChanges: [], projectWorkflows: [] }
}

function replaceClosingModels(agentId: string): Agent {
  const found = closingModelsOf(readStoredAgent(agentId).flowYaml)
  if (found.length === 0) throw new BackendError('invalid_input', 'this agent uses no model that is closing')
  const moves = Object.fromEntries(found.flatMap((model) => model.steps.map((step) => [step.id, model.replacement])))
  const summary = `Moved off closing models: ${found.map((model) => `${model.model} to ${model.replacement}`).join(', ')}`
  return replaceStoredModels(agentId, moves, summary)
}

/** The model the sample builder writes into new steps: the default, or its replacement once it closed. */
export function sampleWorkingModel(provider: string, model: string): string {
  const closing = toClosingModel(provider, model, [])
  return closing?.closed ? closing.replacement : model
}

export const sampleModelLifecycleBackend = {
  getDefaultModelClosing: (): Promise<ClosingModel | null> =>
    respondWith(() => {
      const choice = readSampleDefaultModel()
      return toClosingModel(choice.provider, choice.name, [])
    }),
  listClosingModels: (agentId: string, version: number | null): Promise<AgentClosingModels> => respondWith(() => listClosingModels(agentId, version)),
  replaceClosingModels: (agentId: string): Promise<Agent> => respondWith(() => replaceClosingModels(agentId)),
}
