import { render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { MemoryRouter, Route, Routes, useLocation } from 'react-router-dom'
import type { CollabMember, CollabRole } from '@/api/collabTypes'
import { Sidebar } from '@/components/layout/Sidebar'
import { resetStudioSessionForTests } from '@/host/webSession'
import { setHostKindForTests, tauriHost, webHost } from '@/host'
import { adminPath, adminTabPattern, adminTabPath, routePaths } from '@/routes'
import { AdminPage, AdminTabPage } from './AdminPage'
import { pickOption } from '@/test/selectUtils'

const monthStart = new Date(new Date().getFullYear(), new Date().getMonth(), 1)

function member(id: string, name: string, role: CollabRole): CollabMember {
  return { id, name, email: `${name.toLowerCase()}@acme.test`, color: '#2DD4BF', role }
}

interface StudioState {
  role: CollabRole
  members: CollabMember[]
  calls: Array<{ command: string; args: Record<string, unknown> }>
  /** Calls of the admin API, `METHOD path` with the JSON body when there is one. */
  admin: Array<{ request: string; body: unknown }>
  fetched: string[]
  /** What `/api/admin/changes` answers; without it that route is not there (an older Studio). */
  changes?: unknown[]
}

/** Graphrt Studio in tests: the web host answered by hand, plus the activity log over fetch. */
function useStudio({ role = 'owner' as CollabRole, members }: { role?: CollabRole; members?: CollabMember[] } = {}): StudioState {
  setHostKindForTests('web')
  const state: StudioState = {
    role,
    members: members ?? [member('acct_ana', 'Ana', 'owner'), member('acct_budi', 'Budi', 'operator'), member('acct_citra', 'Citra', 'viewer')],
    calls: [],
    admin: [],
    fetched: [],
  }
  const failedToday = new Date()
  vi.spyOn(webHost, 'listen').mockResolvedValue(() => {})
  vi.spyOn(webHost, 'invoke').mockImplementation(async (command, args = {}) => {
    state.calls.push({ command, args })
    switch (command) {
      case 'get_usage_summary':
        return { from: monthStart.toISOString(), runCount: 12, runsWithUsage: 9, usage: { promptTokens: 30_000, completionTokens: 18_000, totalTokens: 48_000 } }
      case 'list_runs':
        return [
          { id: 'r1', agentId: 'a1', agentVersion: 1, trigger: 'manual', status: 'failed', startedAt: failedToday.toISOString(), finishedAt: failedToday.toISOString(), outputs: null, errorMessage: 'The shop did not answer', errorType: null, pauseReasons: null },
          { id: 'r2', agentId: 'a1', agentVersion: 1, trigger: 'manual', status: 'succeeded', startedAt: failedToday.toISOString(), finishedAt: failedToday.toISOString(), outputs: null, errorMessage: null, errorType: null, pauseReasons: null },
        ]
      case 'list_agents':
        return []
      case 'list_online_runs':
        return { runs: [], problems: [] }
      default:
        throw { code: 'not_found', message: `No ${command} in this test` }
    }
  })
  vi.stubGlobal(
    'fetch',
    vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = String(input)
      const method = init?.method ?? 'GET'
      state.fetched.push(url)
      const path = new URL(url, 'http://studio.test').pathname
      const body: unknown = typeof init?.body === 'string' ? JSON.parse(init.body) : undefined
      const json = (answer: unknown, status = 200) => new Response(JSON.stringify(answer), { status })
      if (path === '/session') return json({ signedIn: true, csrfToken: 'tok', role: state.role, team: 'insignia', loginUrl: '/auth/login' })
      if (state.role !== 'owner') return json({ code: 'forbidden', message: 'Only owners' }, 403)
      if (path === '/api/admin/changes') return state.changes ? json({ changes: state.changes }) : json({ code: 'not_found', message: path }, 404)
      if (path.startsWith('/api/admin/audit')) {
        const cursor = new URL(url, 'http://studio.test').searchParams.get('cursor')
        const entries = cursor
          ? [{ seq: 1, at_ms: 1_764_600_000_000, event: { actor: { kind: 'user', id: 'acct_ana', email: 'ana@acme.test' }, action: 'invite.create', target: 'inv_1', outcome: 'ok' } }]
          : [
              { seq: 3, at_ms: 1_764_700_000_000, event: { actor: { kind: 'user', id: 'acct_ana', email: 'ana@acme.test', role: 'owner' }, action: 'member.role', target: 'acct_budi', outcome: 'ok' } },
              { seq: 2, at_ms: 1_764_650_000_000, event: { actor: { kind: 'user', id: 'acct_budi', email: 'budi@acme.test' }, action: 'secret.set', target: 'OPENAI_API_KEY', outcome: 'denied' } },
            ]
        return json({ entries, next_cursor: cursor ? null : 'page2' })
      }
      state.admin.push({ request: `${method} ${path}`, body })
      if (path === '/api/admin/members' && method === 'GET') return json({ workspaceName: 'Insignia', me: { id: 'acct_ana' }, members: state.members })
      if (path.startsWith('/api/admin/members/')) {
        const accountId = decodeURIComponent(path.split('/').pop() ?? '')
        const next = method === 'DELETE' ? null : (body as { role: CollabRole }).role
        const owners = state.members.filter((candidate) => candidate.role === 'owner')
        if (owners.length === 1 && owners[0]?.id === accountId && next !== 'owner') return json({ code: 'conflict', message: 'The last owner stays' }, 409)
        state.members = next === null ? state.members.filter((candidate) => candidate.id !== accountId) : state.members.map((candidate) => (candidate.id === accountId ? { ...candidate, role: next } : candidate))
        return json({})
      }
      if (path === '/api/admin/invites' && method === 'POST') return json({ link: 'https://studio.test/join#abc', expires_ms: 1 }, 201)
      if (path === '/api/admin/invites') return json({ invites: [{ id: 'inv_1', role: 'operator', email: null, max_uses: 20, uses: 2, expires_ms: Date.now() + 86_400_000, created_ms: 1, created_by: 'acct_ana' }] })
      if (path.startsWith('/api/admin/invites/')) return json({ revoked: true })
      if (path === '/api/admin/secrets') return json({ secrets: [{ name: 'OPENAI_API_KEY', updated_ms: Date.now() - 3_600_000, updated_by: 'Ana' }] })
      return json({ code: 'not_found', message: path }, 404)
    }),
  )
  return state
}

function LocationProbe() {
  const location = useLocation()
  return <span data-testid="location">{location.pathname + location.search}</span>
}

function renderAdmin(path: string = adminTabPath('overview')) {
  return render(
    <MemoryRouter initialEntries={[path]}>
      <Routes>
        <Route path={adminPath} element={<AdminPage />} />
        <Route path={adminTabPattern} element={<AdminTabPage />} />
        <Route path={routePaths.home} element={<span>Home screen</span>} />
        <Route path={routePaths.runs} element={<span>Runs screen</span>} />
      </Routes>
      <LocationProbe />
    </MemoryRouter>,
  )
}

beforeEach(() => {
  resetStudioSessionForTests()
})

afterEach(() => {
  setHostKindForTests(null)
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
})

describe('Admin access', () => {
  it.each<CollabRole>(['viewer', 'operator'])('sends %s Home and never calls the owner endpoints', async (role) => {
    const studio = useStudio({ role })
    renderAdmin()
    expect(await screen.findByText('Home screen')).toBeInTheDocument()
    expect(studio.calls.map((call) => call.command)).not.toContain('collab_secrets')
    expect(studio.calls.map((call) => call.command)).not.toContain('collab_invites')
  })

  it('sends the desktop app Home without asking any team', async () => {
    setHostKindForTests('tauri')
    const invoke = vi.spyOn(tauriHost, 'invoke').mockRejectedValue({ code: 'internal', message: 'not expected' })
    renderAdmin()
    expect(await screen.findByText('Home screen')).toBeInTheDocument()
    expect(invoke).not.toHaveBeenCalledWith('collab_workspaces', expect.anything())
  })

  it('opens /admin on the overview', async () => {
    useStudio()
    renderAdmin(adminPath)
    expect(await screen.findByRole('heading', { name: 'Admin' })).toBeInTheDocument()
    expect(screen.getByTestId('location')).toHaveTextContent('/admin/overview')
  })

  it('shows the Admin link in the sidebar to owners only', async () => {
    useStudio({ role: 'owner' })
    const { unmount } = render(<MemoryRouter><Sidebar /></MemoryRouter>)
    expect(await screen.findByRole('link', { name: 'Admin' })).toHaveAttribute('href', '/admin/overview')
    unmount()
    vi.restoreAllMocks()
    resetStudioSessionForTests()
    useStudio({ role: 'operator' })
    render(<MemoryRouter><Sidebar /></MemoryRouter>)
    await screen.findByRole('link', { name: 'Runs' })
    await waitFor(() => expect(screen.queryByRole('link', { name: 'Admin' })).not.toBeInTheDocument())
  })
})

describe('Admin overview', () => {
  it('shows runs and tokens of the month, today\'s failures, the failed runs and the secrets, without any money', async () => {
    useStudio()
    renderAdmin()
    expect(await screen.findByText('Runs this month')).toBeInTheDocument()
    expect(await screen.findByText('12')).toBeInTheDocument()
    expect(screen.getByText('48K')).toBeInTheDocument()
    expect(screen.getByText('Runs failed today').nextElementSibling).toHaveTextContent('1')
    const failed = await screen.findByRole('region', { name: 'Latest failed runs' })
    expect(within(failed).getByRole('link', { name: 'See all failed runs' })).toHaveAttribute('href', '/runs?status=failed')
    expect(within(failed).getByRole('link', { name: 'Open' })).toHaveAttribute('href', '/runs?runId=r1')
    const secrets = await screen.findByRole('region', { name: 'Team secrets' })
    expect(within(secrets).getByText('OPENAI_API_KEY')).toBeInTheDocument()
    expect(within(secrets).getByText(/Changed by Ana/)).toBeInTheDocument()
    expect(document.body.textContent).not.toMatch(/USD|\$/)
  })
})

describe('Admin members', () => {
  it('lists the team in cards with their roles', async () => {
    useStudio()
    renderAdmin(adminTabPath('members'))
    expect(await screen.findByRole('combobox', { name: 'Role of Budi' })).toHaveAttribute('data-value', 'operator')
    expect(screen.getByRole('combobox', { name: 'Role of Citra' })).toHaveAttribute('data-value', 'viewer')
    expect(screen.getByText('You')).toBeInTheDocument()
  })

  it('changes a role at once', async () => {
    const studio = useStudio()
    renderAdmin(adminTabPath('members'))
    await pickOption(userEvent.setup(), await screen.findByRole('combobox', { name: 'Role of Citra' }), 'operator')
    await waitFor(() => expect(studio.admin).toContainEqual({ request: 'PUT /api/admin/members/acct_citra', body: { role: 'operator' } }))
  })

  it('asks before removing someone and only then removes them', async () => {
    const studio = useStudio()
    renderAdmin(adminTabPath('members'))
    await userEvent.click(await screen.findByRole('button', { name: 'Remove Budi' }))
    const dialog = screen.getByRole('alertdialog', { name: 'Remove Budi from the team?' })
    expect(studio.admin.some((call) => call.request.startsWith('DELETE'))).toBe(false)
    await userEvent.click(within(dialog).getByRole('button', { name: 'Remove' }))
    await waitFor(() => expect(studio.admin).toContainEqual({ request: 'DELETE /api/admin/members/acct_budi', body: undefined }))
    await waitFor(() => expect(screen.queryByRole('combobox', { name: 'Role of Budi' })).not.toBeInTheDocument())
  })

  it('keeps the dialog away when the person cancels', async () => {
    const studio = useStudio()
    renderAdmin(adminTabPath('members'))
    await userEvent.click(await screen.findByRole('button', { name: 'Remove Budi' }))
    await userEvent.click(within(screen.getByRole('alertdialog')).getByRole('button', { name: 'Cancel' }))
    expect(screen.queryByRole('alertdialog')).not.toBeInTheDocument()
    expect(studio.admin.some((call) => call.request.startsWith('DELETE'))).toBe(false)
  })

  it('refuses to demote or remove the only owner', async () => {
    const studio = useStudio()
    renderAdmin(adminTabPath('members'))
    await pickOption(userEvent.setup(), await screen.findByRole('combobox', { name: 'Role of Ana' }), 'operator')
    expect(screen.getByRole('alertdialog', { name: 'The team needs an owner' })).toHaveTextContent('Ana is the only owner')
    await userEvent.click(screen.getByRole('button', { name: 'Got it' }))
    await userEvent.click(screen.getByRole('button', { name: 'Remove Ana' }))
    expect(screen.getByRole('alertdialog', { name: 'The team needs an owner' })).toBeInTheDocument()
    expect(studio.admin.some((call) => call.request.startsWith('PUT') || call.request.startsWith('DELETE'))).toBe(false)
  })

  it('asks before demoting one of two owners', async () => {
    const studio = useStudio({ members: [member('acct_ana', 'Ana', 'owner'), member('acct_dewi', 'Dewi', 'owner')] })
    renderAdmin(adminTabPath('members'))
    await pickOption(userEvent.setup(), await screen.findByRole('combobox', { name: 'Role of Dewi' }), 'viewer')
    expect(screen.getByRole('alertdialog', { name: 'Change Dewi to Viewer?' })).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Change role' }))
    await waitFor(() => expect(studio.admin).toContainEqual({ request: 'PUT /api/admin/members/acct_dewi', body: { role: 'viewer' } }))
  })

  it('makes an invite link for the picked role and cancels an open invite', async () => {
    const studio = useStudio()
    renderAdmin(adminTabPath('members'))
    await pickOption(userEvent.setup(), await screen.findByRole('combobox', { name: 'Role' }), 'viewer')
    await userEvent.click(screen.getByRole('button', { name: 'Make invite link' }))
    expect(await screen.findByDisplayValue('https://studio.test/join#abc')).toBeInTheDocument()
    expect(studio.admin).toContainEqual({ request: 'POST /api/admin/invites', body: { role: 'viewer', max_uses: 20, expires_hours: 168 } })
    await userEvent.click(await screen.findByRole('button', { name: 'Cancel invite' }))
    await waitFor(() => expect(studio.admin).toContainEqual({ request: 'DELETE /api/admin/invites/inv_1', body: undefined }))
  })
})

describe('Admin activity log', () => {
  it('shows the newest page, pages on with the cursor and filters', async () => {
    const studio = useStudio()
    renderAdmin(adminTabPath('audit'))
    const table = await screen.findByRole('table')
    expect(within(table).getByText('ana@acme.test')).toBeInTheDocument()
    expect(within(table).getByText('Refused')).toBeInTheDocument()
    expect(screen.getByRole('link', { name: 'Export' })).toHaveAttribute('href', '/api/admin/audit/export')

    await userEvent.click(screen.getByRole('button', { name: 'Older entries' }))
    expect(await screen.findByText('Page 2')).toBeInTheDocument()
    expect(studio.fetched.some((url) => url.includes('cursor=page2'))).toBe(true)

    await pickOption(userEvent.setup(), screen.getByLabelText('Result'), 'denied')
    await pickOption(userEvent.setup(), screen.getByLabelText('What'), 'secret.')
    await userEvent.click(screen.getByRole('button', { name: 'Show' }))
    await waitFor(() => expect(studio.fetched.at(-1)).toMatch(/action=secret\.&outcome=denied|outcome=denied&.*action=secret\./))
    expect(studio.fetched.at(-1)).not.toContain('cursor=')
    expect(screen.getByRole('link', { name: 'Export' }).getAttribute('href')).toContain('outcome=denied')
  })

  it('lists the keys, secrets and publishing changed in Studio, names only', async () => {
    const studio = useStudio()
    studio.changes = [
      { at_ms: 1_764_700_000_000, actor_id: 'acct_ana', actor_name: 'Ana', action: 'secret.set', target: 'CRM_TOKEN', outcome: 'ok' },
      { at_ms: 1_764_650_000_000, actor_id: 'acct_budi', actor_name: 'Budi', action: 'key.set', target: 'anthropic', outcome: 'denied' },
    ]
    renderAdmin(adminTabPath('audit'))
    expect(await screen.findByText('Keys, secrets and publishing')).toBeInTheDocument()
    expect(await screen.findByText('Saved a secret')).toBeInTheDocument()
    expect(screen.getByText('CRM_TOKEN')).toBeInTheDocument()
    expect(screen.getByText('Saved a model key')).toBeInTheDocument()
    expect(studio.fetched.some((url) => url.startsWith('/api/admin/changes'))).toBe(true)
  })

  it('shows no changes card on a Studio that does not have the list yet', async () => {
    useStudio()
    renderAdmin(adminTabPath('audit'))
    await screen.findByRole('table')
    expect(screen.queryByText('Keys, secrets and publishing')).not.toBeInTheDocument()
  })

  it('says so when this Studio has no activity log yet', async () => {
    useStudio()
    vi.stubGlobal(
      'fetch',
      vi.fn(async (input: RequestInfo | URL) => (String(input) === '/session' ? new Response(JSON.stringify({ signedIn: true, csrfToken: 't', role: 'owner', loginUrl: '/l' })) : new Response('', { status: 404 }))),
    )
    renderAdmin(adminTabPath('audit'))
    expect(await screen.findByText(/activity log is not available on this Studio yet/)).toBeInTheDocument()
  })

  it('does not ask for a backwards date range', async () => {
    const studio = useStudio()
    renderAdmin(adminTabPath('audit'))
    await screen.findByRole('table')
    const askedBefore = studio.fetched.length
    await userEvent.type(screen.getByLabelText('From'), '2026-12-05')
    await userEvent.type(screen.getByLabelText('Until'), '2026-12-01')
    expect(screen.getByText('The start date is after the end date.')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Show' })).toBeDisabled()
    expect(studio.fetched.length).toBe(askedBefore)
  })
})
