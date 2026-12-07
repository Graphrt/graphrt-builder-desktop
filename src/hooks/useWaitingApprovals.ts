import { useMemo } from 'react'
import type { Run } from '@/api/types'
import { buildPausedRunItems } from '@/pages/home-dashboard/homeViewModel'
import type { AttentionItem } from '@/pages/home-dashboard/homeDashboardTypes'
import { useAgentNames } from './useAgentNames'
import { useRuns } from './useRuns'

/** Runs that wait for someone's approval, live; null while loading. */
export function useWaitingRuns(): { runs: Run[] | null; error: Error | null } {
  const { data, error } = useRuns({ status: 'paused' })
  return { runs: data, error }
}

/**
 * One row per agent with a run waiting for approval (its newest one), each opening the run to
 * answer it. The same rows Home shows under "Needs you".
 */
export function useWaitingApprovals(): { items: AttentionItem[] | null; runCount: number; error: Error | null } {
  const { runs, error } = useWaitingRuns()
  const agentName = useAgentNames()
  const items = useMemo(() => (runs ? buildPausedRunItems(runs, agentName) : null), [runs, agentName])
  return { items, runCount: runs?.length ?? 0, error }
}
