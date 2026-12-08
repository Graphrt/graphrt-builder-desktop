import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { setHostKindForTests } from '@/host'
import { lastStudioSession, parseStudioSession, resetStudioSessionForTests } from '@/host/webSession'
import { signOutOfAccount, studioSignInPath } from '../signOut'

const collabSignOut = vi.hoisted(() => vi.fn())
vi.mock('@/api/collab', () => ({ signOutOfCollab: collabSignOut }))

const signedIn = { signedIn: true, csrfToken: 'token-1', user: { name: 'Ada', email: 'ada@example.com' }, role: 'owner', team: 'core', loginUrl: '/auth/login?return_to=/' }
const signedOut = { signedIn: false, loginUrl: '/auth/login?return_to=/' }

function jsonResponse(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } })
}

describe('signOutOfAccount', () => {
  beforeEach(() => {
    resetStudioSessionForTests()
    collabSignOut.mockReset()
  })
  afterEach(() => {
    setHostKindForTests(null)
    vi.restoreAllMocks()
  })

  it('in Studio posts /auth/logout with the cookie and CSRF token, then goes to the sign-in page', async () => {
    setHostKindForTests('web')
    const fetchMock = vi.fn(async (url: string, _init?: RequestInit) => (url === '/session' ? jsonResponse(signedIn) : jsonResponse(signedOut)))
    vi.stubGlobal('fetch', fetchMock)
    const navigate = vi.fn()
    expect(await signOutOfAccount(navigate)).toBeNull()
    const logoutCall = fetchMock.mock.calls.find(([url]) => url === '/auth/logout')
    expect(logoutCall?.[1]).toMatchObject({ method: 'POST', credentials: 'same-origin', headers: { 'X-CSRF-Token': 'token-1' } })
    expect(navigate).toHaveBeenCalledWith(studioSignInPath)
    expect(lastStudioSession()?.signedIn).toBe(false)
    expect(collabSignOut).not.toHaveBeenCalled()
    vi.unstubAllGlobals()
  })

  it('in Studio stays on the page and reports when the server refuses', async () => {
    setHostKindForTests('web')
    vi.stubGlobal('fetch', vi.fn(async (url: string) => (url === '/session' ? jsonResponse(signedIn) : jsonResponse({}, 500))))
    const navigate = vi.fn()
    await expect(signOutOfAccount(navigate)).rejects.toThrow('HTTP 500')
    expect(navigate).not.toHaveBeenCalled()
    vi.unstubAllGlobals()
  })

  it('in Studio asks for the current token and tries again when the token is stale', async () => {
    setHostKindForTests('web')
    let sessionCalls = 0
    const tokens: string[] = []
    vi.stubGlobal(
      'fetch',
      vi.fn(async (url: string, init?: RequestInit) => {
        if (url === '/session') return jsonResponse({ ...signedIn, csrfToken: sessionCalls++ === 0 ? 'old' : 'new' })
        tokens.push((init?.headers as Record<string, string>)['X-CSRF-Token'])
        return tokens.length === 1 ? jsonResponse({ code: 'forbidden', message: 'x' }, 403) : jsonResponse(signedOut)
      }),
    )
    const navigate = vi.fn()
    await signOutOfAccount(navigate)
    expect(tokens).toEqual(['old', 'new'])
    expect(navigate).toHaveBeenCalledOnce()
    vi.unstubAllGlobals()
  })

  it('in Studio treats an already ended session (401) as signed out', async () => {
    setHostKindForTests('web')
    vi.stubGlobal('fetch', vi.fn(async (url: string) => (url === '/session' ? jsonResponse(signedIn) : jsonResponse({}, 401))))
    const navigate = vi.fn()
    await signOutOfAccount(navigate)
    expect(navigate).toHaveBeenCalledOnce()
    vi.unstubAllGlobals()
  })

  it('on the desktop signs out of the team server and does not touch the page', async () => {
    setHostKindForTests('tauri')
    const status = { server: 'https://collab.graphrt.com', defaultServer: 'https://collab.graphrt.com', signedIn: false, account: null }
    collabSignOut.mockResolvedValue(status)
    const fetchMock = vi.fn()
    vi.stubGlobal('fetch', fetchMock)
    const navigate = vi.fn()
    expect(await signOutOfAccount(navigate)).toBe(status)
    expect(fetchMock).not.toHaveBeenCalled()
    expect(navigate).not.toHaveBeenCalled()
    vi.unstubAllGlobals()
  })

  it('parses the signed-out answer the server gives', () => {
    expect(parseStudioSession(signedOut).signedIn).toBe(false)
  })
})
