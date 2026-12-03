import { useEffect, useSyncExternalStore } from 'react'
import { getAgentCollab, onAgentCollabChanged } from '@/api/collab'
import { getHost } from '@/host'
import { fetchStudioSession, lastStudioSession, onStudioSessionChanged } from '@/host/webSession'
import { messages } from '@/i18n'

/**
 * Whether the person may change things, in one place. Every button, box or link that changes
 * data (delete, rename, send a change, publish, release, new agent…) asks this hook instead of
 * looking at roles itself.
 *
 * "May not" comes from the same two places as the "View only" label:
 * - the agent's sharing state (`readOnly`, the person's role in the team for this agent), and
 * - in Graphrt Studio, the team role of the signed-in session (`viewer`).
 * Everything else, including the desktop app of a single owner, may change.
 *
 * The role is read again when the app learns it may have changed: the team server's agent
 * sharing event, a changed session (Studio asks `/session` again), or a rejected request.
 */

/** Agents whose sharing state is known: true = view only. */
const readOnlyByAgent = new Map<string, boolean>()
const loading = new Map<string, Promise<void>>()
const listeners = new Set<() => void>()
let stopListeningToRoleChanges: Promise<() => void> | null = null
let subscriberCount = 0

function notify(): void {
  for (const listener of listeners) listener()
}

async function loadAgentAccess(agentId: string): Promise<void> {
  const pending = loading.get(agentId)
  if (pending) return pending
  const request = (async () => {
    try {
      const collab = await getAgentCollab(agentId)
      if (readOnlyByAgent.get(agentId) !== collab.readOnly) {
        readOnlyByAgent.set(agentId, collab.readOnly)
        notify()
      }
    } catch {
      // The sharing state could not be read: keep what is known; the server still checks every change.
    } finally {
      loading.delete(agentId)
    }
  })()
  loading.set(agentId, request)
  return request
}

function reloadKnownAgents(): void {
  for (const agentId of readOnlyByAgent.keys()) void loadAgentAccess(agentId)
}

function startListening(): void {
  subscriberCount += 1
  if (stopListeningToRoleChanges) return
  stopListeningToRoleChanges = onAgentCollabChanged((agentId) => {
    // The server says the sharing or the role of this agent changed; Studio's session role goes with it.
    void loadAgentAccess(agentId)
    if (getHost().kind === 'web') void fetchStudioSession().catch(() => undefined)
  }).then((stop) => {
    const stopSession = onStudioSessionChanged(reloadKnownAgents)
    return () => {
      stop()
      stopSession()
    }
  })
}

function stopListening(): void {
  subscriberCount -= 1
  if (subscriberCount > 0 || !stopListeningToRoleChanges) return
  const stopping = stopListeningToRoleChanges
  stopListeningToRoleChanges = null
  void stopping.then((stop) => stop())
}

function subscribe(listener: () => void): () => void {
  listeners.add(listener)
  // The session of Studio (who, which role) is read straight from `lastStudioSession`: re-render when it changes.
  const stopSession = onStudioSessionChanged(listener)
  return () => {
    listeners.delete(listener)
    stopSession()
  }
}

/** True when this Studio session is a viewer of the team. */
function isStudioViewer(): boolean {
  return getHost().kind === 'web' && lastStudioSession()?.role === 'viewer'
}

export interface ChangeAccess {
  /** False for a viewer: hide or disable what changes data. */
  canChange: boolean
  /** Why, in plain words, to show next to a disabled control; null when the person may change. */
  reason: string | null
}

/**
 * @param agentId - The agent on screen, so its own sharing role counts; leave out for things that are not about one agent ("New agent")
 * @returns `{ canChange, reason }`; `canChange` is true while the role is not known yet
 *
 * @example
 * const { canChange, reason } = useCanChange(agent.id)
 * <Button disabled={!canChange} title={reason ?? undefined}>Delete agent</Button>
 */
export function useCanChange(agentId?: string): ChangeAccess {
  const isViewer = useSyncExternalStore(
    subscribe,
    () => isStudioViewer() || (agentId !== undefined && readOnlyByAgent.get(agentId) === true),
    () => false,
  )
  useEffect(() => {
    startListening()
    if (getHost().kind === 'web' && lastStudioSession() === null) void fetchStudioSession().catch(() => undefined)
    return stopListening
  }, [])
  useEffect(() => {
    if (agentId !== undefined && !readOnlyByAgent.has(agentId)) void loadAgentAccess(agentId)
  }, [agentId])
  return isViewer ? { canChange: false, reason: messages().collab.viewerCannotChange } : { canChange: true, reason: null }
}

/** Forgets what is known (tests). */
export function resetCanChangeForTests(): void {
  readOnlyByAgent.clear()
  loading.clear()
  notify()
}
