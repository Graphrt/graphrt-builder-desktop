import { BackendError } from '@/api/client'
import { useEffect } from 'react'
import { defaultModelChangedEvent, getDefaultModel } from '@/api/credentials'
import type { ModelChoice } from '@/api/types'
import { useAsyncData, type AsyncDataState } from './useAsyncData'

/**
 * The model new agents use, or null when no provider is connected (the backend answers
 * `missing_credentials`). Other failures are passed on.
 *
 * @returns The default model or null (Promise<ModelChoice | null>)
 * @throws BackendError - for any failure other than `missing_credentials`
 */
export async function readDefaultModelOrNull(): Promise<ModelChoice | null> {
  try {
    return await getDefaultModel()
  } catch (modelError) {
    if (modelError instanceof BackendError && modelError.code === 'missing_credentials') return null
    throw modelError
  }
}

/**
 * Calls `reload` whenever the default model changes anywhere in the app (`setDefaultModel`), so two parts of one
 * screen that show it never disagree.
 */
export function useReloadOnDefaultModelChange(reload: () => unknown): void {
  useEffect(() => {
    const listener = () => void reload()
    window.addEventListener(defaultModelChangedEvent, listener)
    return () => window.removeEventListener(defaultModelChangedEvent, listener)
  }, [reload])
}

/**
 * Loads the default model on mount and again whenever it changes; `data` is null while loading and when none is
 * set, so check `isLoading` to tell them apart.
 *
 * @returns `{ data: ModelChoice | null, error, isLoading, reload }` (AsyncDataState<ModelChoice | null>)
 */
export function useDefaultModel(): AsyncDataState<ModelChoice | null> {
  const state = useAsyncData(readDefaultModelOrNull, [])
  useReloadOnDefaultModelChange(state.reload)
  return state
}
