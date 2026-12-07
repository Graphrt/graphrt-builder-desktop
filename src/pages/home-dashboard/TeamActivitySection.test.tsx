import { render, screen, within } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { setHostKindForTests, webHost } from '@/host'
import { describeTeamEvent } from './teamActivityText'
import { TeamActivitySection } from './TeamActivitySection'

afterEach(() => {
  setHostKindForTests(null)
  vi.restoreAllMocks()
})

function renderSection() {
  return render(
    <MemoryRouter>
      <TeamActivitySection />
    </MemoryRouter>,
  )
}

describe('describeTeamEvent', () => {
  it('says who did what, and names a schedule when nobody started the run', () => {
    const base = { id: 'e', at: '2026-12-07T10:00:00Z', agentId: 'a', agentName: 'Sales report', runId: null }
    expect(describeTeamEvent({ ...base, kind: 'run_started', actor: { id: 'u', name: 'Dewi' } })).toBe('Dewi ran Sales report')
    expect(describeTeamEvent({ ...base, kind: 'run_succeeded', actor: null })).toBe('A schedule finished Sales report')
    expect(describeTeamEvent({ ...base, kind: 'comment_added', actor: null })).toBe('Someone commented on Sales report')
    expect(describeTeamEvent({ ...base, kind: 'member_joined', actor: { id: 'u', name: 'Raka' }, agentName: null })).toBe('Raka joined the team')
  })
})

describe('TeamActivitySection', () => {
  it('lists what the team did in Studio (sample host)', async () => {
    renderSection()
    const section = await screen.findByRole('region', { name: 'Team activity' })
    expect(await within(section).findByText('Raka Pratama answered a question of Catering assistant')).toBeInTheDocument()
  })

  it('shows nothing at all in the desktop app, not an empty box', () => {
    setHostKindForTests('tauri')
    const { container } = renderSection()
    expect(container).toBeEmptyDOMElement()
  })

  it('has a quiet empty state in Studio when nothing happened yet', async () => {
    setHostKindForTests('web')
    vi.spyOn(webHost, 'invoke').mockResolvedValue({ events: [] })
    renderSection()
    expect(await screen.findByText(/Nothing yet\. Runs, approvals and comments/)).toBeInTheDocument()
  })

  it('hides while the Studio server does not know the team commands', async () => {
    setHostKindForTests('web')
    const invoke = vi.spyOn(webHost, 'invoke').mockRejectedValue({ code: 'not_found', message: 'unexpected command list_team_activity' })
    const { container } = renderSection()
    await vi.waitFor(() => expect(invoke).toHaveBeenCalled())
    await vi.waitFor(() => expect(container).toBeEmptyDOMElement())
  })
})
