import { BackendError } from '@/api/client'
import { isUnsupportedByServer, listComments, listTeamActivity, parseComments, parseTeamActivity } from '@/api/teamActivity'
import { setHostKindForTests, webHost } from '@/host'

afterEach(() => {
  setHostKindForTests(null)
  vi.restoreAllMocks()
})

describe('parseTeamActivity', () => {
  it('keeps well formed events and drops the rest', () => {
    const events = parseTeamActivity({
      events: [
        { id: 'e1', at: '2026-12-07T10:00:00Z', kind: 'run_started', actor: { id: 'u1', name: 'Dewi' }, agentId: 'a1', agentName: 'Sales report', runId: 'r1' },
        { id: 'e2', at: '2026-12-07T10:01:00Z', kind: 'run_succeeded', actor: null },
        { id: 'e3', at: '2026-12-07T10:02:00Z', kind: 'something_new' },
        { at: '2026-12-07T10:03:00Z', kind: 'run_started' },
        'not an event',
      ],
    })
    expect(events.map((event) => event.id)).toEqual(['e1', 'e2'])
    expect(events[0]).toMatchObject({ actor: { id: 'u1', name: 'Dewi' }, agentName: 'Sales report', runId: 'r1' })
    expect(events[1]).toMatchObject({ actor: null, agentId: null })
  })

  it('reads nothing from an answer of the wrong shape', () => {
    expect(parseTeamActivity(null)).toEqual([])
    expect(parseTeamActivity({ events: 'no' })).toEqual([])
  })
})

describe('parseComments', () => {
  it('needs an id, an author, a text and a time', () => {
    const target = { kind: 'run', id: 'r1' } as const
    const comments = parseComments(
      {
        comments: [
          { id: 'c1', author: { id: 'u1', name: 'Raka' }, text: 'Looks right', createdAt: '2026-12-07T10:00:00Z', isMine: true },
          { id: 'c2', author: null, text: 'No author', createdAt: '2026-12-07T10:00:00Z' },
          { id: 'c3', author: { id: 'u1', name: 'Raka' }, text: '', createdAt: '2026-12-07T10:00:00Z' },
        ],
      },
      target,
    )
    expect(comments).toEqual([{ id: 'c1', target, author: { id: 'u1', name: 'Raka' }, text: 'Looks right', createdAt: '2026-12-07T10:00:00Z', isMine: true }])
  })
})

describe('a Studio server that does not know the team commands', () => {
  it('is told apart from a real failure', () => {
    expect(isUnsupportedByServer(new BackendError('not_found', 'unexpected command list_team_activity'))).toBe(true)
    expect(isUnsupportedByServer(new BackendError('internal', 'The Studio server answered HTTP 404'))).toBe(true)
    expect(isUnsupportedByServer(new BackendError('database', 'locked'))).toBe(false)
    expect(isUnsupportedByServer(new Error('x'))).toBe(false)
  })

  it('answers with nothing to show instead of an error', async () => {
    setHostKindForTests('web')
    vi.spyOn(webHost, 'invoke').mockRejectedValue({ code: 'not_found', message: 'unexpected command list_team_activity' })
    await expect(listTeamActivity()).resolves.toEqual({ supported: false, events: [] })
    await expect(listComments({ kind: 'run', id: 'r1' })).resolves.toEqual({ supported: false, comments: [] })
  })

  it('still reports a real failure', async () => {
    setHostKindForTests('web')
    vi.spyOn(webHost, 'invoke').mockRejectedValue({ code: 'database', message: 'locked' })
    await expect(listTeamActivity()).rejects.toThrow('locked')
  })

  it('asks the server for the latest events', async () => {
    setHostKindForTests('web')
    const invoke = vi.spyOn(webHost, 'invoke').mockResolvedValue({ events: [] })
    await expect(listTeamActivity(5)).resolves.toEqual({ supported: true, events: [] })
    expect(invoke).toHaveBeenCalledWith('list_team_activity', { limit: 5 })
  })
})
