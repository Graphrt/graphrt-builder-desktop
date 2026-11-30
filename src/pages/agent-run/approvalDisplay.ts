import { toolCallActions } from '@/api/pauseReasons'
import type { PendingApproval, PendingToolCall } from '@/api/runReviewTypes'
import { formatNumber, messages } from '@/i18n'
import { humanizePluginName } from '@/lib/pluginDisplayName'

/**
 * Display text for approval cards and rows: an approval's deadline ("Expires in 2h"), what
 * happens then, and the tool a tool call question is about with its arguments as pretty JSON.
 */

const minuteMs = 60 * 1000
const hourMs = 60 * minuteMs
const dayMs = 24 * hourMs
/** Below this many hours the minutes are shown too ("Expires in 1h 30m"). */
const hoursShownWithMinutes = 10

function describeDuration(durationMs: number): string {
  const t = messages().agentRun
  if (durationMs >= dayMs) return t.daysShort(Math.floor(durationMs / dayMs))
  if (durationMs >= hourMs) {
    const hours = Math.floor(durationMs / hourMs)
    const minutes = Math.floor((durationMs % hourMs) / minuteMs)
    return minutes > 0 && hours < hoursShownWithMinutes ? t.hoursMinutesShort(hours, minutes) : t.hoursShort(hours)
  }
  if (durationMs >= minuteMs) return t.minutesShort(Math.floor(durationMs / minuteMs))
  return messages().agentRun.lessThanAMinute
}

/**
 * Time left before an approval expires.
 *
 * @param expiresAt - The deadline (ISO 8601) or null (string | null)
 * @param now - Current time in ms (number)
 * @returns "Expires in 2h", "Expiring now" once past, or null without a deadline (string | null)
 *
 * @example
 * describeTimeLeft('2026-11-21T12:00:00Z', Date.parse('2026-11-21T10:00:00Z')) // "Expires in 2h"
 */
export function describeTimeLeft(expiresAt: string | null, now: number): string | null {
  if (!expiresAt) return null
  const deadline = Date.parse(expiresAt)
  if (Number.isNaN(deadline)) return null
  const timeLeftMs = deadline - now
  return timeLeftMs <= 0 ? messages().agentRun.expiringNow : messages().agentRun.expiresIn(describeDuration(timeLeftMs))
}

/** "then Skip" / "then the run stops"; null when the question never expires. */
export function describeTimeoutOutcome(approval: PendingApproval): string | null {
  if (!approval.expiresAt) return null
  const onTimeout = approval.onTimeout ?? { kind: 'stop' }
  if (onTimeout.kind === 'stop') return messages().agentRun.thenTheRunStops
  const title = approval.actions.find((action) => action.id === onTimeout.action)?.title ?? onTimeout.action
  return messages().agentRun.thenAction(title)
}

/** "Expires in 2h, then Skip": the deadline line of a card; null without a deadline. */
export function describeDeadline(approval: PendingApproval, now: number): string | null {
  const timeLeft = describeTimeLeft(approval.expiresAt, now)
  if (!timeLeft) return null
  const outcome = describeTimeoutOutcome(approval)
  return outcome ? `${timeLeft}, ${outcome}` : timeLeft
}

/** "whatsapp-web › send_message", or the name the model called when the provider is unknown. */
export function describeToolName(toolCall: PendingToolCall): string {
  return toolCall.provider ? `${toolCall.provider} › ${toolCall.tool ?? toolCall.name}` : toolCall.name
}

/** The arguments as indented JSON (text arguments as they are). */
export function formatToolArguments(toolArguments: unknown): string {
  if (typeof toolArguments === 'string') return toolArguments
  if (toolArguments === null || toolArguments === undefined) return '{}'
  return JSON.stringify(toolArguments, null, 2)
}

/** "phone: +62 · text: Halo…": the arguments on one line, for list rows. */
export function summarizeToolArguments(toolArguments: unknown): string {
  if (!toolArguments || typeof toolArguments !== 'object' || Array.isArray(toolArguments)) return formatToolArguments(toolArguments)
  return Object.entries(toolArguments as Record<string, unknown>)
    .map(([name, argumentValue]) => `${name}: ${typeof argumentValue === 'string' ? argumentValue : JSON.stringify(argumentValue)}`)
    .join(' · ')
}

/** What a tool call would do that cannot be taken back: `pays` or `sends` (its plugin's declared effects), else null. */
export type ToolCallImpact = 'pays' | 'sends'

export function toolCallImpact(toolCall: PendingToolCall): ToolCallImpact | null {
  const effects = toolCall.effects ?? []
  if (effects.includes('pay')) return 'pays'
  if (effects.includes('send')) return 'sends'
  return null
}

/** Providers that are not plugins: other agents and MCP servers (`mcp:<name>`). */
function isPluginProvider(provider: string): boolean {
  return provider !== 'agents' && !provider.startsWith('mcp:') && provider !== 'mcp'
}

/**
 * The plugin a tool call belongs to, as people read it ("Telegram Bot"), or null when the call is
 * not a plugin's (another agent, an MCP server) or the provider is unknown.
 */
export function describeToolPlugin(toolCall: PendingToolCall, displayNames: Readonly<Record<string, string>> = {}): string | null {
  const provider = toolCall.provider
  if (!provider || !isPluginProvider(provider)) return null
  return displayNames[provider] ?? humanizePluginName(provider)
}

/** "chat_id" / "chatId" → "Chat id": an argument name as a label. */
export function humanizeArgumentName(name: string): string {
  const words = name
    .replace(/([a-z0-9])([A-Z])/g, '$1 $2')
    .split(/[\s_.-]+/)
    .filter(Boolean)
    .map((word) => word.toLowerCase())
  const text = words.join(' ')
  return text ? text.charAt(0).toUpperCase() + text.slice(1) : name
}

/** One argument of a tool call, as a label and the value to show. */
export interface ToolArgumentRow {
  name: string
  label: string
  value: string
}

/** Names of arguments whose numbers are identifiers or numbers to dial, never grouped (`chat_id`, `phoneNumber`, `zip`). */
const identifierNamePattern = /(^|[_\s-])id$|[a-z]Id$|^id$|phone|number|code|zip|postal/i

/**
 * Text as written; a number with the language's digit grouping (1.500.000) unless its name says it
 * is an identifier; anything else as compact JSON.
 */
function describeArgumentValue(name: string, argumentValue: unknown): string {
  if (typeof argumentValue === 'string') return argumentValue
  if (typeof argumentValue === 'number' && Number.isFinite(argumentValue) && !identifierNamePattern.test(name)) {
    return formatNumber(argumentValue, { maximumFractionDigits: 20 })
  }
  return typeof argumentValue === 'number' ? String(argumentValue) : JSON.stringify(argumentValue)
}

/**
 * The arguments of a tool call as label / value rows, in the order the agent wrote them: text as
 * it is, amounts with digit grouping (identifiers as written), yes/no as written, lists and objects as compact JSON. Empty for arguments that
 * are not an object (those are shown as they are).
 */
export function toolArgumentRows(toolArguments: unknown): ToolArgumentRow[] {
  if (!toolArguments || typeof toolArguments !== 'object' || Array.isArray(toolArguments)) return []
  return Object.entries(toolArguments as Record<string, unknown>).map(([name, argumentValue]) => ({
    name,
    label: humanizeArgumentName(name),
    value: describeArgumentValue(name, argumentValue),
  }))
}

/** The title of an action button: Allow / Decline of a tool call in the app's language, a form's own title otherwise. */
export function approvalActionTitle(approval: PendingApproval, action: { id: string; title: string }): string {
  if (!approval.toolCall) return action.title
  return toolCallActions.find((localized) => localized.id === action.id)?.title ?? action.title
}
