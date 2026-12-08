import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { setHostKindForTests } from '@/host'
import { resetStudioSessionForTests } from '@/host/webSession'
import { SidebarTeams } from './SidebarTeams'

const signedIn = { signedIn: true, csrfToken: 't', user: { name: 'Ada', email: 'ada@example.com' }, role: 'owner', team: 'acme', loginUrl: '/auth/login?return_to=/' }
const teams = {
  current: 'acme',
  teams: [
    { slug: 'acme', name: 'Acme', url: 'https://acme.studio.graphrt.com/', owner: true, current: true },
    { slug: 'bravo', name: 'Bravo Co', url: 'https://bravo.studio.graphrt.com/', owner: false, current: false },
  ],
  createUrl: 'https://studio.graphrt.com/signup',
  atLimit: false,
}

function respond(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } })
}

function stubServer(teamsAnswer: () => Response) {
  const fetchMock = vi.fn(async (url: string) => (url === '/session' ? respond(signedIn) : teamsAnswer()))
  vi.stubGlobal('fetch', fetchMock)
  return fetchMock
}

describe('SidebarTeams', () => {
  beforeEach(() => resetStudioSessionForTests())
  afterEach(() => {
    setHostKindForTests(null)
    vi.unstubAllGlobals()
  })

  it('shows nothing on the desktop', () => {
    setHostKindForTests('tauri')
    const { container } = render(<SidebarTeams />)
    expect(container).toBeEmptyDOMElement()
  })

  it('names the team you are in and lists the teams only when opened', async () => {
    setHostKindForTests('web')
    const fetchMock = stubServer(() => respond(teams))
    render(<SidebarTeams />)
    const button = await screen.findByRole('button', { name: /Team: acme/ })
    expect(fetchMock.mock.calls.some(([url]) => url === '/__cell/teams')).toBe(false)
    await userEvent.click(button)
    const acme = await screen.findByRole('menuitem', { name: /Acme/ })
    expect(acme).toHaveAttribute('aria-current', 'true')
    expect(acme).toHaveAttribute('href', 'https://acme.studio.graphrt.com/')
    expect(screen.getByRole('menuitem', { name: /Bravo Co/ })).toHaveAttribute('href', 'https://bravo.studio.graphrt.com/')
    expect(screen.getByText('Owner')).toBeInTheDocument()
    expect(screen.getByText('Member')).toBeInTheDocument()
    expect(screen.getByRole('menuitem', { name: 'Create a new team' })).toHaveAttribute('href', 'https://studio.graphrt.com/signup')
  })

  it('has no create link when this Studio has no signup', async () => {
    setHostKindForTests('web')
    stubServer(() => respond({ ...teams, createUrl: null }))
    render(<SidebarTeams />)
    await userEvent.click(await screen.findByRole('button', { name: /Team: acme/ }))
    await screen.findByRole('menuitem', { name: /Acme/ })
    expect(screen.queryByRole('menuitem', { name: 'Create a new team' })).not.toBeInTheDocument()
  })

  it('tells the person when the list cannot be loaded', async () => {
    setHostKindForTests('web')
    stubServer(() => respond({}, 502))
    render(<SidebarTeams />)
    await userEvent.click(await screen.findByRole('button', { name: /Team: acme/ }))
    expect(await screen.findByRole('alert')).toHaveTextContent('Could not load your teams')
  })

  it('disappears when the server has no team list (a Studio that is not in a cell)', async () => {
    setHostKindForTests('web')
    stubServer(() => respond({}, 404))
    const { container } = render(<SidebarTeams />)
    await userEvent.click(await screen.findByRole('button', { name: /Team: acme/ }))
    await vi.waitFor(() => expect(container).toBeEmptyDOMElement())
  })
})
