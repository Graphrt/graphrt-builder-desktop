import { listPartialRuns } from '@/api/runSummary'
import type { PartialFailure } from '@/api/runSummaryTypes'
import type { Run } from '@/api/types'
import { useAsyncData } from './useAsyncData'

const noPartialRuns = new Map<string, PartialFailure[]>()

/** The mark is an extra on a list: a run that cannot be read for it is shown as it was before. */
async function loadPartialRuns(runIds: string[]): Promise<Map<string, PartialFailure[]>> {
  try {
    return new Map((await listPartialRuns(runIds)).map((run) => [run.runId, run.partial]))
  } catch (error) {
    console.warn('Could not read which runs finished in part', error)
    return noPartialRuns
  }
}

/**
 * Which of `runs` succeeded with something that failed on the way, by run id (the yellow mark of Home and the run history).
 * Empty while loading and for runs that did all of their work.
 *
 * @param runs - The runs of a list; null while it loads (Run[] | null)
 * @returns What failed, by run id (Map<string, PartialFailure[]>)
 */
export function usePartialRuns(runs: Run[] | null): Map<string, PartialFailure[]> {
  const succeededIds = (runs ?? []).filter((run) => run.status === 'succeeded').map((run) => run.id)
  const { data } = useAsyncData(() => loadPartialRuns(succeededIds), [succeededIds.join(',')])
  return data ?? noPartialRuns
}
