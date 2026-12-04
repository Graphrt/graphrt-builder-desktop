import { afterEach, describe, expect, it, vi } from 'vitest'
import { refreshStudioSession, resetStudioSessionForTests } from '../webSession'
import { keepStudioTabTitle, studioTabTitle } from '../webTitle'

afterEach(() => {
  vi.unstubAllGlobals()
  resetStudioSessionForTests()
})

describe('studioTabTitle', () => {
  it('is the product name without a team', () => {
    expect(studioTabTitle(undefined)).toBe('Graphrt Studio')
    expect(studioTabTitle('  ')).toBe('Graphrt Studio')
  })

  it('puts the team in front of the product name', () => {
    expect(studioTabTitle('insignia')).toBe('insignia · Graphrt Studio')
  })
})

describe('keepStudioTabTitle', () => {
  it('starts as the product name and adds the team once the session names it', async () => {
    const answer = { signedIn: true, csrfToken: 'x', team: 'insignia', loginUrl: '/auth/login?return_to=/' }
    vi.stubGlobal('fetch', vi.fn<typeof fetch>().mockResolvedValue(new Response(JSON.stringify(answer), { status: 200, headers: { 'Content-Type': 'application/json' } })))
    const stop = keepStudioTabTitle()
    expect(document.title).toBe('Graphrt Studio')
    await refreshStudioSession()
    expect(document.title).toBe('insignia · Graphrt Studio')
    stop()
  })
})
