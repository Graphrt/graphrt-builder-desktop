import { render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { setHostKindForTests } from '@/host'
import { resetStudioSessionForTests } from '@/host/webSession'
import { SidebarSignOut } from './SidebarSignOut'

const signedIn = { signedIn: true, csrfToken: 't', user: { name: 'Ada', email: 'ada@example.com' }, role: 'viewer', team: 'core', loginUrl: '/auth/login?return_to=/' }

function respond(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } })
}

describe('SidebarSignOut', () => {
  beforeEach(() => resetStudioSessionForTests())
  afterEach(() => {
    setHostKindForTests(null)
    vi.unstubAllGlobals()
  })

  it('shows nothing on the desktop', () => {
    setHostKindForTests('tauri')
    const { container } = render(<SidebarSignOut />)
    expect(container).toBeEmptyDOMElement()
  })

  it('in Studio names the person and signs out with a click', async () => {
    setHostKindForTests('web')
    const fetchMock = vi.fn(async (url: string) => (url === '/session' ? respond(signedIn) : respond({ signedIn: false, loginUrl: '/auth/login?return_to=/' })))
    vi.stubGlobal('fetch', fetchMock)
    const assign = vi.fn()
    vi.stubGlobal('location', { ...window.location, assign })
    render(<SidebarSignOut />)
    expect(await screen.findByText('Signed in as Ada')).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Sign out' }))
    await waitFor(() => expect(assign).toHaveBeenCalledWith('/'))
    expect(fetchMock.mock.calls.some(([url]) => url === '/auth/logout')).toBe(true)
  })

  it('in Studio tells the person when the server refuses and keeps the button', async () => {
    setHostKindForTests('web')
    vi.stubGlobal('fetch', vi.fn(async (url: string) => (url === '/session' ? respond(signedIn) : respond({}, 500))))
    render(<SidebarSignOut />)
    await userEvent.click(await screen.findByRole('button', { name: 'Sign out' }))
    expect(await screen.findByRole('alert')).toHaveTextContent('Could not sign out')
    expect(screen.getByRole('button', { name: 'Sign out' })).toBeEnabled()
  })

  it('shows nothing when nobody is signed in', async () => {
    setHostKindForTests('web')
    vi.stubGlobal('fetch', vi.fn(async () => respond({ signedIn: false, loginUrl: '/auth/login?return_to=/' })))
    const { container } = render(<SidebarSignOut />)
    await waitFor(() => expect(fetch).toHaveBeenCalled())
    expect(container).toBeEmptyDOMElement()
  })
})
