import type { AgentKind, BuildRequest } from '@/api/types'

/** Router state that screen 02 passes to screen 03: `navigate(path, { state: { buildRequest } })`. */
export interface BuildRequestLocationState {
  buildRequest: BuildRequest
}

const agentKinds: AgentKind[] = ['task', 'chatbot', 'chain', 'team']

function isAgentKindOrNull(value: unknown): value is AgentKind | null {
  return value === null || agentKinds.includes(value as AgentKind)
}

/**
 * Reads the build request from router state, or null when the screen was opened
 * directly (screen index, reload) or the state has an unexpected shape.
 *
 * @param locationState - `useLocation().state` (unknown)
 * @returns The request to build (BuildRequest | null)
 */
export function readBuildRequest(locationState: unknown): BuildRequest | null {
  if (!locationState || typeof locationState !== 'object' || !('buildRequest' in locationState)) return null
  const { buildRequest } = locationState as { buildRequest: unknown }
  if (!buildRequest || typeof buildRequest !== 'object') return null
  const { description, kind, exampleFiles, contextFiles, knowledgeFiles, mode } = buildRequest as {
    description?: unknown
    kind?: unknown
    exampleFiles?: unknown
    contextFiles?: unknown
    knowledgeFiles?: unknown
    mode?: unknown
  }
  if (typeof description !== 'string' || !isAgentKindOrNull(kind ?? null)) return null
  const request: BuildRequest = { description, kind: (kind ?? null) as AgentKind | null }
  const paths = (value: unknown): string[] | null =>
    Array.isArray(value) && value.length > 0 && value.every((path) => typeof path === 'string') ? (value as string[]) : null
  const chosen = { exampleFiles: paths(exampleFiles), contextFiles: paths(contextFiles), knowledgeFiles: paths(knowledgeFiles) }
  if (chosen.exampleFiles) request.exampleFiles = chosen.exampleFiles
  if (chosen.contextFiles) request.contextFiles = chosen.contextFiles
  if (chosen.knowledgeFiles) request.knowledgeFiles = chosen.knowledgeFiles
  if (typeof mode === 'string' && mode.trim()) request.mode = mode
  return request
}
