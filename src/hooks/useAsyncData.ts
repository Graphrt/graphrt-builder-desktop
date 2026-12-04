import { useCallback, useEffect, useRef, useState, type DependencyList } from 'react'
import { readCached, writeCached } from '@/lib/dataCache'
import { toError } from '@/lib/errors'

/** What every data hook returns. `data` stays on screen while a reload is running. */
export interface AsyncDataState<Data> {
  data: Data | null
  error: Error | null
  isLoading: boolean
  /** Loads again; resolves once the new data (or error) is in state. */
  reload: () => Promise<void>
}

/** Optional behaviour of {@link useAsyncData}. */
export interface AsyncDataOptions {
  /**
   * Shows the last answer under this key at once while the fresh one loads (Graphrt Studio
   * only, see `lib/dataCache`). The key must name everything the loader depends on, e.g.
   * `agent:${agentId}`. Use it for lists, not for secrets.
   */
  cacheKey?: string
}

/**
 * Loads data with `loadData` when the component mounts and whenever `dependencies`
 * change. Responses that arrive after a newer request started, or after unmount,
 * are ignored, so a slow answer never overwrites a fresher one.
 *
 * @param loadData - Async loader, e.g. `() => getAgent(agentId)` (() => Promise<Data>)
 * @param dependencies - Values the loader reads; a change triggers a new load (DependencyList)
 * @param options - Optional `cacheKey` to show the last answer first (AsyncDataOptions)
 * @returns `{ data, error, isLoading, reload }` (AsyncDataState<Data>)
 *
 * @example
 * const { data: agent, error, isLoading } = useAsyncData(() => getAgent(agentId), [agentId])
 */
export function useAsyncData<Data>(loadData: () => Promise<Data>, dependencies: DependencyList, options: AsyncDataOptions = {}): AsyncDataState<Data> {
  const { cacheKey } = options
  const cacheKeyRef = useRef(cacheKey)
  cacheKeyRef.current = cacheKey
  const [data, setData] = useState<Data | null>(() => (cacheKey ? readCached<Data>(cacheKey) : null))
  const [error, setError] = useState<Error | null>(null)
  const [isLoading, setIsLoading] = useState(true)
  const latestRequestIdRef = useRef(0)
  const isMountedRef = useRef(true)
  // The caller lists what the loader depends on, like useEffect.
  const stableLoadData = useCallback(loadData, dependencies)

  const reload = useCallback(async () => {
    latestRequestIdRef.current += 1
    const requestId = latestRequestIdRef.current
    const requestCacheKey = cacheKeyRef.current
    const isLatestRequest = () => isMountedRef.current && requestId === latestRequestIdRef.current
    setIsLoading(true)
    try {
      const loadedData = await stableLoadData()
      if (!isLatestRequest()) return
      setData(loadedData)
      setError(null)
      if (requestCacheKey) writeCached(requestCacheKey, loadedData)
    } catch (rawError) {
      if (!isLatestRequest()) return
      setError(toError(rawError))
    } finally {
      if (isLatestRequest()) setIsLoading(false)
    }
  }, [stableLoadData])

  useEffect(() => {
    isMountedRef.current = true
    // New dependencies mean different data: never show the previous one meanwhile (only
    // what was cached for the new ones, if anything).
    setData(cacheKeyRef.current ? readCached<Data>(cacheKeyRef.current) : null)
    setError(null)
    void reload()
    return () => {
      isMountedRef.current = false
    }
  }, [reload])

  return { data, error, isLoading, reload }
}
