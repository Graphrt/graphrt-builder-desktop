import { render, screen, waitFor } from '@testing-library/react'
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

  it('keeps only Sign out when the server has no team list (a Studio that is not in a cell)', async () => {
    setHostKindForTests('web')
    stubServer(() => respond({}, 404))
    render(<SidebarTeams />)
    await userEvent.click(await screen.findByRole('button', { name: /Team: acme/ }))
    expect(await screen.findByRole('menuitem', { name: 'Sign out' })).toBeInTheDocument()
    expect(screen.queryByRole('menuitem', { name: 'Create a new team' })).not.toBeInTheDocument()
    expect(screen.queryByRole('alert')).not.toBeInTheDocument()
  })

  it('names the person in the menu and signs out from it', async () => {
    setHostKindForTests('web')
    const fetchMock = stubServer(() => respond(teams))
    const assign = vi.fn()
    vi.stubGlobal('location', { ...window.location, assign })
    render(<SidebarTeams />)
    const button = await screen.findByRole('button', { name: 'Team: acme, signed in as Ada' })
    await userEvent.click(button)
    expect(await screen.findByText('Signed in as Ada')).toBeInTheDocument()
    fetchMock.mockImplementation(async (url: string) => (url === '/session' ? respond(signedIn) : respond({ signedIn: false, loginUrl: '/auth/login?return_to=/' })))
    await userEvent.click(screen.getByRole('menuitem', { name: 'Sign out' }))
    await waitFor(() => expect(assign).toHaveBeenCalledWith('/'))
    expect(fetchMock.mock.calls.some(([url]) => url === '/auth/logout')).toBe(true)
  })

  it('tells the person when the server refuses the sign out and keeps the item', async () => {
    setHostKindForTests('web')
    stubServer(() => respond({}, 500))
    render(<SidebarTeams />)
    await userEvent.click(await screen.findByRole('button', { name: /Team: acme/ }))
    await userEvent.click(await screen.findByRole('menuitem', { name: 'Sign out' }))
    expect(await screen.findByText(/Could not sign out/)).toBeInTheDocument()
    expect(screen.getByRole('menuitem', { name: 'Sign out' })).toBeEnabled()
  })

  it('closes on Escape and gives the focus back to the button', async () => {
    setHostKindForTests('web')
    stubServer(() => respond(teams))
    render(<SidebarTeams />)
    const button = await screen.findByRole('button', { name: /Team: acme/ })
    await userEvent.click(button)
    await screen.findByRole('menuitem', { name: /Acme/ })
    await userEvent.keyboard('{ArrowDown}')
    await userEvent.keyboard('{Escape}')
    expect(screen.queryByRole('menu')).not.toBeInTheDocument()
    expect(button).toHaveFocus()
  })

  it('shows nothing when nobody is signed in', async () => {
    setHostKindForTests('web')
    vi.stubGlobal('fetch', vi.fn(async () => respond({ signedIn: false, loginUrl: '/auth/login?return_to=/' })))
    const { container } = render(<SidebarTeams />)
    await waitFor(() => expect(fetch).toHaveBeenCalled())
    expect(container).toBeEmptyDOMElement()
  })
})
