import { renderHook, waitFor } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { resetStudioSessionForTests } from '@/host/webSession'
import { useAirgapped } from '../useAirgapped'

const hostKind = vi.hoisted(() => ({ value: 'web' }))
vi.mock('@/host', () => ({ getHost: () => ({ kind: hostKind.value }) }))

function answerSession(body: unknown) {
  vi.stubGlobal('fetch', vi.fn(async () => new Response(JSON.stringify(body), { status: 200 })))
}

describe('useAirgapped', () => {
  afterEach(() => {
    resetStudioSessionForTests()
    vi.unstubAllGlobals()
    hostKind.value = 'web'
  })

  it('is false until the server has said, and true when it says airgapped', async () => {
    answerSession({ signedIn: true, csrfToken: 't', role: 'owner', airgapped: true })
    const { result } = renderHook(() => useAirgapped())
    expect(result.current).toBe(false)
    await waitFor(() => expect(result.current).toBe(true))
  })

  it('stays false when the server does not say so', async () => {
    answerSession({ signedIn: true, csrfToken: 't', role: 'owner' })
    const { result } = renderHook(() => useAirgapped())
    await new Promise((resolve) => setTimeout(resolve, 20))
    expect(result.current).toBe(false)
  })

  it('is always false in the desktop app', () => {
    hostKind.value = 'tauri'
    const { result } = renderHook(() => useAirgapped())
    expect(result.current).toBe(false)
  })
})
