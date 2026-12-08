import { afterEach, describe, expect, it, vi } from 'vitest'
import { fetchStudioTeams, parseStudioTeams } from '../studioTeams'

const answer = {
  current: 'acme',
  teams: [
    { slug: 'acme', name: 'Acme', url: 'https://acme.studio.graphrt.com/', owner: true, current: true },
    { slug: 'bravo', name: '', url: 'https://bravo.studio.graphrt.com/', owner: false, current: false },
  ],
  createUrl: 'https://studio.graphrt.com/signup',
  atLimit: false,
}

describe('parseStudioTeams', () => {
  it('keeps the teams, the current one and the signup address', () => {
    const parsed = parseStudioTeams(answer)
    expect(parsed.teams.map((team) => [team.slug, team.owner, team.current])).toEqual([
      ['acme', true, true],
      ['bravo', false, false],
    ])
    expect(parsed.teams[1].name).toBe('bravo')
    expect(parsed.createUrl).toBe('https://studio.graphrt.com/signup')
  })

  it('drops a team whose address is not a web address, and an unusable signup address', () => {
    const parsed = parseStudioTeams({
      teams: [{ slug: 'evil', name: 'Evil', url: 'javascript:alert(1)', owner: true, current: false }, 'x', null],
      createUrl: 'javascript:alert(1)',
      atLimit: true,
    })
    expect(parsed.teams).toEqual([])
    expect(parsed.createUrl).toBeNull()
    expect(parsed.atLimit).toBe(true)
  })

  it('refuses something that is not a team list', () => {
    expect(() => parseStudioTeams({})).toThrow()
    expect(() => parseStudioTeams(null)).toThrow()
  })
})

describe('fetchStudioTeams', () => {
  afterEach(() => vi.unstubAllGlobals())

  it('reads the list with the cookie of the page', async () => {
    const fetchMock = vi.fn(async () => new Response(JSON.stringify(answer), { status: 200 }))
    vi.stubGlobal('fetch', fetchMock)
    expect((await fetchStudioTeams())?.teams).toHaveLength(2)
    expect(fetchMock).toHaveBeenCalledWith('/__cell/teams', expect.objectContaining({ credentials: 'same-origin' }))
  })

  it('is null when the server has no team list, and throws when it refuses', async () => {
    vi.stubGlobal('fetch', vi.fn(async () => new Response('', { status: 404 })))
    expect(await fetchStudioTeams()).toBeNull()
    vi.stubGlobal('fetch', vi.fn(async () => new Response('', { status: 502 })))
    await expect(fetchStudioTeams()).rejects.toThrow('HTTP 502')
  })
})
