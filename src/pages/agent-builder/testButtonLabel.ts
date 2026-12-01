import type { FlowSummary } from '@/api/types'
import { messages } from '@/i18n'

/** "place", "places" or the Indonesian "tempat" as a whole word of a step title. */
const placeWordPattern = /\b(places?|tempat)\b/i

/**
 * Whether the agent repeats its steps once per place: a "For each place" step.
 * Only such an agent is tested "with 1 place".
 */
export function iteratesOverPlaces(flowSummary: FlowSummary | null): boolean {
  if (!flowSummary) return false
  return flowSummary.steps.some((flowStep) => flowStep.nodeType === 'iteration' && placeWordPattern.test(flowStep.title))
}

/**
 * The label of the builder's main Test action: "Test with 1 place" for an agent that goes
 * through places one at a time, "Test this agent" for every other agent (a report, a reply).
 *
 * @example testButtonLabel(null) // 'Test this agent'
 */
export function testButtonLabel(flowSummary: FlowSummary | null): string {
  return iteratesOverPlaces(flowSummary) ? messages().builder.testWith1Place : messages().agentRun.testThisAgent
}
