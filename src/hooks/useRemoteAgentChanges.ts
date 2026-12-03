import { useCallback, useEffect, useRef } from 'react'
import { onSharedAgentChanged } from '@/api/collab'
import { useBackendSubscription } from './useBackendSubscription'
import { notifyAgentsChanged } from './useAgents'

/**
 * Keeps a screen current while other people change the agent it shows (a shared agent on the
 * team server, or Graphrt Studio): when the team server says someone else saved a change,
 * `refresh` runs once so the screen loads the new name, steps and graph. Bursts of events
 * (several saves in a row) run one refresh at a time and one more afterwards, never a pile.
 * The agent lists (sidebar, Home) reload as well.
 *
 * Unsaved edits on the screen are not touched here: the Nodes view merges them onto the new
 * version itself and asks when both sides changed the same step.
 *
 * @param agentId - The agent on screen (string)
 * @param refresh - Loads the agent and everything shown from it again (() => Promise<void> | void)
 */
export function useRemoteAgentChanges(agentId: string, refresh: () => Promise<void> | void): void {
  const refreshRef = useRef(refresh)
  refreshRef.current = refresh
  const isRefreshingRef = useRef(false)
  const isRefreshQueuedRef = useRef(false)
  const isMountedRef = useRef(true)

  useEffect(() => {
    isMountedRef.current = true
    return () => {
      isMountedRef.current = false
    }
  }, [])

  const subscribe = useCallback(
    (onEvent: (changedAgentId: string) => void) => onSharedAgentChanged((changedAgentId) => changedAgentId === agentId && onEvent(changedAgentId)),
    [agentId],
  )

  const handleChange = useCallback(() => {
    notifyAgentsChanged()
    if (isRefreshingRef.current) {
      isRefreshQueuedRef.current = true
      return
    }
    isRefreshingRef.current = true
    void (async () => {
      try {
        do {
          isRefreshQueuedRef.current = false
          try {
            await refreshRef.current()
          } catch (refreshError) {
            console.error('Could not load the change someone else made', refreshError)
          }
        } while (isRefreshQueuedRef.current && isMountedRef.current)
      } finally {
        isRefreshingRef.current = false
      }
    })()
  }, [])

  useBackendSubscription<string>(subscribe, handleChange)
}
