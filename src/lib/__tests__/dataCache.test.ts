import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { setHostKindForTests } from '@/host'
import { refreshStudioSession, reportStudioSignedOut, resetStudioSessionForTests } from '@/host/webSession'
import { clearDataCache, readCached, resetDataCacheForTests, writeCached } from '../dataCache'

/** Answers the next `GET /session` as this person (or as nobody). */
async function signInAs(email: string | null, team = 'acme', role: 'viewer' | 'operator' | 'owner' = 'owner') {
  const body = email
    ? { signedIn: true, csrfToken: 'token', user: { email, name: email }, team, role, loginUrl: '/auth/login' }
    : { signedIn: false, loginUrl: '/auth/login' }
  vi.stubGlobal('fetch', vi.fn().mockResolvedValue({ ok: true, json: async () => body }))
  await refreshStudioSession()
}

describe('data cache', () => {
  beforeEach(() => {
    setHostKindForTests('web')
    window.sessionStorage.clear()
  })
  afterEach(() => {
    resetDataCacheForTests()
    resetStudioSessionForTests()
    setHostKindForTests(null)
    vi.unstubAllGlobals()
  })

  it('gives back what was written for the same person', async () => {
    await signInAs('ana@acme.test')
    writeCached('agents', [{ id: 'a1' }])
    expect(readCached('agents')).toEqual([{ id: 'a1' }])
  })

  it('survives a reload: a fresh memory reads the tab storage', async () => {
    await signInAs('ana@acme.test')
    writeCached('agents', [{ id: 'a1' }])
    const stored = window.sessionStorage.getItem('graphrt.ui-cache.v1:agents')
    expect(stored).not.toBeNull()
    resetDataCacheForTests() // memory (and storage) gone; put back what the old page left in the tab
    window.sessionStorage.setItem('graphrt.ui-cache.v1:agents', stored ?? '')
    expect(readCached('agents')).toEqual([{ id: 'a1' }])
  })

  it('never hands one person the entries of another', async () => {
    await signInAs('ana@acme.test')
    writeCached('agents', ['ana-agent'])
    await signInAs('bo@acme.test')
    expect(readCached('agents')).toBeNull()
  })

  it('never hands another team the entries of the previous team', async () => {
    await signInAs('ana@acme.test', 'acme')
    writeCached('agents', ['acme-agent'])
    await signInAs('ana@acme.test', 'globex')
    expect(readCached('agents')).toBeNull()
    expect(window.sessionStorage.getItem('graphrt.ui-cache.v1:agents')).toBeNull()
  })

  it('does not return an entry stored for another person even if the session event was missed', async () => {
    await signInAs('ana@acme.test')
    resetDataCacheForTests()
    window.sessionStorage.setItem('graphrt.ui-cache.v1:agents', JSON.stringify({ scope: '["bo@acme.test","acme","owner"]', value: ['bo-agent'] }))
    expect(readCached('agents')).toBeNull()
  })

  it('empties everything when the person signs out', async () => {
    await signInAs('ana@acme.test')
    writeCached('agents', ['a'])
    writeCached('runs', ['r'])
    reportStudioSignedOut()
    expect(window.sessionStorage.length).toBe(0)
    await signInAs('ana@acme.test')
    expect(readCached('agents')).toBeNull()
    expect(readCached('runs')).toBeNull()
  })

  it('does nothing when nobody is signed in', async () => {
    await signInAs(null)
    writeCached('agents', ['a'])
    expect(readCached('agents')).toBeNull()
    expect(window.sessionStorage.length).toBe(0)
  })

  it('is off outside Graphrt Studio', async () => {
    await signInAs('ana@acme.test')
    setHostKindForTests('tauri')
    writeCached('agents', ['a'])
    expect(readCached('agents')).toBeNull()
  })

  it('clearDataCache forgets memory and storage', async () => {
    await signInAs('ana@acme.test')
    writeCached('agents', ['a'])
    clearDataCache()
    expect(readCached('agents')).toBeNull()
    expect(window.sessionStorage.length).toBe(0)
  })

  it('keeps serving from memory when the tab storage refuses the write', async () => {
    await signInAs('ana@acme.test')
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
      throw new Error('quota')
    })
    writeCached('agents', ['a'])
    expect(readCached('agents')).toEqual(['a'])
    vi.restoreAllMocks()
  })
})
