import { act, renderHook, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { setHostKindForTests } from '@/host'
import { refreshStudioSession, resetStudioSessionForTests } from '@/host/webSession'
import { resetDataCacheForTests, writeCached } from '@/lib/dataCache'
import { useAsyncData } from '../useAsyncData'
import { useLoadedData } from '../useRunData'

async function signInAs(email: string) {
  const body = { signedIn: true, csrfToken: 't', user: { email, name: email }, team: 'acme', role: 'owner', loginUrl: '/l' }
  vi.stubGlobal('fetch', vi.fn().mockResolvedValue({ ok: true, json: async () => body }))
  await refreshStudioSession()
}

describe('stale-while-revalidate', () => {
  beforeEach(async () => {
    setHostKindForTests('web')
    window.sessionStorage.clear()
    await signInAs('ana@acme.test')
  })
  afterEach(() => {
    resetDataCacheForTests()
    resetStudioSessionForTests()
    setHostKindForTests(null)
    vi.unstubAllGlobals()
  })

  it('useAsyncData shows the cached list at once, then the fresh one, and stores it', async () => {
    writeCached('agents', ['old'])
    let resolveLoad: (value: string[]) => void = () => undefined
    const load = () => new Promise<string[]>((resolve) => (resolveLoad = resolve))
    const { result } = renderHook(() => useAsyncData(load, [], { cacheKey: 'agents' }))
    expect(result.current.data).toEqual(['old'])
    expect(result.current.isLoading).toBe(true)
    await act(async () => resolveLoad(['fresh']))
    await waitFor(() => expect(result.current.data).toEqual(['fresh']))
    expect(result.current.isLoading).toBe(false)
    const { result: next } = renderHook(() => useAsyncData(() => new Promise<string[]>(() => undefined), [], { cacheKey: 'agents' }))
    expect(next.current.data).toEqual(['fresh'])
  })

  it('useAsyncData starts empty without a cache key', async () => {
    writeCached('agents', ['old'])
    const { result } = renderHook(() => useAsyncData(() => new Promise<string[]>(() => undefined), []))
    expect(result.current.data).toBeNull()
  })

  it('useAsyncData keeps the cached list when the refresh fails, and reports the error', async () => {
    writeCached('agents', ['old'])
    const { result } = renderHook(() => useAsyncData(() => Promise.reject(new Error('offline')), [], { cacheKey: 'agents' }))
    await waitFor(() => expect(result.current.error?.message).toBe('offline'))
    expect(result.current.data).toEqual(['old'])
  })

  it('useAsyncData swaps to what was cached for the new key, never the previous data', async () => {
    writeCached('item:a', ['A'])
    writeCached('item:b', ['B'])
    const pending = () => new Promise<string[]>(() => undefined)
    const { result, rerender } = renderHook(({ id }) => useAsyncData(() => pending(), [id], { cacheKey: `item:${id}` }), { initialProps: { id: 'a' } })
    expect(result.current.data).toEqual(['A'])
    rerender({ id: 'b' })
    expect(result.current.data).toEqual(['B'])
    rerender({ id: 'c' })
    expect(result.current.data).toBeNull()
  })

  it('useLoadedData shows the cached value first and refreshes it', async () => {
    writeCached('runs:x', ['old'])
    const { result } = renderHook(() => useLoadedData(() => Promise.resolve(['fresh']), [], 'runs:x'))
    expect(result.current.data).toEqual(['old'])
    await waitFor(() => expect(result.current.data).toEqual(['fresh']))
    const { result: again } = renderHook(() => useLoadedData(() => new Promise<string[]>(() => undefined), [], 'runs:x'))
    expect(again.current.data).toEqual(['fresh'])
  })

  it('shows nothing cached for another person', async () => {
    writeCached('agents', ['ana-only'])
    await signInAs('bo@acme.test')
    const { result } = renderHook(() => useAsyncData(() => new Promise<string[]>(() => undefined), [], { cacheKey: 'agents' }))
    expect(result.current.data).toBeNull()
  })
})
