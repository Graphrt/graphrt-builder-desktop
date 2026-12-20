/**
 * What an `agent` step (a model that picks and calls tools in a loop) may do, and what it did, in words a business
 * reader follows. The numbers of the safe profile are the ones the builder writes (src-tauri/src/flow/agent_profile.rs):
 * change them in both places.
 */
import { humanizePluginName } from './pluginDisplayName'

/** Most rounds of the tool loop the safe profile allows. */
export const SAFE_MAX_ITERATIONS = 8
/** Most tool calls in one round the safe profile allows. */
export const SAFE_MAX_TOOL_CALLS_PER_TURN = 4
/** graphrt's `max_iterations` when the step sets none. */
const RUNTIME_DEFAULT_ITERATIONS = 10

/** graphrt's personal data check of the step: stop, list what was found, or none. */
export type PiiGuardMode = 'block' | 'warn' | 'off'

/** One tool the step may use: the plugin (or other source) and the action, in plain words. */
export interface AgentToolLabel {
  reference: string
  source: string
  /** `null` for a whole plugin (`crm/*`). */
  action: string | null
}

/** The settings of an agent step that keep it small and safe. */
export interface AgentStepProfile {
  tools: AgentToolLabel[]
  maxIterations: number
  /** `null`: no limit per round. */
  maxToolCallsPerTurn: number | null
  /** Every tool asks first (`require_approval: ["*"]`). */
  asksBeforeEveryTool: boolean
  /** The tools listed under `require_approval`. */
  asksBefore: AgentToolLabel[]
  piiGuard: PiiGuardMode
  /** A limit is above the safe profile (or missing): the step may run longer and cost more than the builder's steps. */
  aboveSafeLimits: boolean
}

function readStrings(value: unknown): string[] {
  if (typeof value === 'string') return [value.trim()].filter(Boolean)
  if (!Array.isArray(value)) return []
  return value.flatMap((entry) => {
    if (typeof entry === 'string') return [entry.trim()].filter(Boolean)
    if (entry && typeof entry === 'object') {
      const fields = entry as Record<string, unknown>
      const name = typeof fields.name === 'string' ? fields.name : typeof fields.tool === 'string' ? fields.tool : null
      return typeof fields.provider === 'string' && name ? [`${fields.provider}/${name}`] : []
    }
    return []
  })
}

function readPositiveInteger(value: unknown): number | null {
  return typeof value === 'number' && Number.isInteger(value) && value > 0 ? value : null
}

function sentenceCase(text: string): string {
  const words = text.replace(/[_.-]+/g, ' ').replace(/([a-z0-9])([A-Z])/g, '$1 $2').trim().toLowerCase()
  return words.charAt(0).toUpperCase() + words.slice(1)
}

/**
 * `crm/update_contact` as `{source: "CRM", action: "Update contact"}`; `crm/*` has no action. The user's own agents
 * (`agents/<id>`) and the workspace file tools are named like a plugin.
 *
 * @example describeAgentTool('mcp:github/create_issue') // { source: 'GitHub', action: 'Create issue', ... }
 */
export function describeAgentTool(reference: string): AgentToolLabel {
  const [provider, name] = reference.includes('/') ? [reference.slice(0, reference.indexOf('/')), reference.slice(reference.indexOf('/') + 1)] : ['', reference]
  const source = humanizePluginName(provider.replace(/^mcp:/, '')) || sentenceCase(reference)
  const action = !name || name === '*' ? null : sentenceCase(name)
  return { reference, source, action }
}

function readPiiGuard(value: unknown): PiiGuardMode | null {
  return value === 'block' || value === 'warn' || value === 'off' ? value : null
}

/**
 * The profile of an agent step from its config; `documentPiiGuard` is the document's own `pii_guard` (the default of
 * every step).
 */
export function readAgentStepProfile(config: Record<string, unknown>, documentPiiGuard?: unknown): AgentStepProfile {
  const tools = readStrings(config.tools)
  const asked = readStrings(config.require_approval)
  const maxIterations = readPositiveInteger(config.max_iterations) ?? RUNTIME_DEFAULT_ITERATIONS
  const maxToolCallsPerTurn = readPositiveInteger(config.max_tool_calls_per_turn)
  const callsAboveLimit = tools.length > 0 && (maxToolCallsPerTurn === null || maxToolCallsPerTurn > SAFE_MAX_TOOL_CALLS_PER_TURN)
  return {
    tools: tools.map(describeAgentTool),
    maxIterations,
    maxToolCallsPerTurn,
    asksBeforeEveryTool: asked.includes('*'),
    asksBefore: asked.filter((entry) => entry !== '*').map(describeAgentTool),
    piiGuard: readPiiGuard(config.pii_guard) ?? readPiiGuard(documentPiiGuard) ?? 'off',
    aboveSafeLimits: maxIterations > SAFE_MAX_ITERATIONS || callsAboveLimit,
  }
}

/** How an agent step ended (`stopped_reason`), as the run screen says it. */
export type AgentStop = 'completed' | 'max_iterations' | 'max_tool_calls' | 'budget' | 'length' | 'handoff' | 'other'

/** One tool call of a run of an agent step. */
export interface AgentToolCallView {
  label: AgentToolLabel
  failed: boolean
}

/** What one run of an agent step did. */
export interface AgentRunView {
  toolCalls: AgentToolCallView[]
  stop: AgentStop | null
  rounds: number | null
  /** What `pii_guard: warn` found ("1 email (message 3 (tool))"): the model saw personal data. */
  personalData: string[]
}

function readStop(value: unknown): AgentStop | null {
  if (typeof value !== 'string' || !value) return null
  const known: AgentStop[] = ['completed', 'max_iterations', 'max_tool_calls', 'budget', 'length', 'handoff']
  return (known as string[]).includes(value) ? (value as AgentStop) : 'other'
}

/**
 * What the outputs of an agent step say it did: its tool calls (`tool_calls`), why it stopped and how many rounds it
 * took. `warnings` are the step's own warnings (`metadata.warnings` of its event): those of the personal data check.
 */
export function readAgentRun(outputs: Record<string, unknown> | null, warnings: readonly string[]): AgentRunView | null {
  if (!outputs) return null
  const calls = Array.isArray(outputs.tool_calls) ? outputs.tool_calls : []
  const toolCalls = calls.flatMap((call): AgentToolCallView[] => {
    if (!call || typeof call !== 'object') return []
    const fields = call as Record<string, unknown>
    const provider = typeof fields.provider === 'string' ? fields.provider : ''
    const tool = typeof fields.tool === 'string' ? fields.tool : typeof fields.name === 'string' ? fields.name : ''
    if (!tool) return []
    return [{ label: describeAgentTool(provider ? `${provider}/${tool}` : tool), failed: fields.is_error === true }]
  })
  const rounds = readPositiveInteger(outputs.iterations)
  const personalData = warnings.filter((warning) => warning.trim().length > 0)
  return { toolCalls, stop: readStop(outputs.stopped_reason), rounds, personalData }
}
