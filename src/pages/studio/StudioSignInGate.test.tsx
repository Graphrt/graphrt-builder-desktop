import { act, render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { setHostKindForTests } from '@/host'
import { reportStudioSignedOut, resetStudioSessionForTests } from '@/host/webSession'
import { StudioSignInGate } from './StudioSignInGate'

const fetchMock = vi.fn<typeof fetch>()

function sessionAnswer(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } })
}

beforeEach(() => {
  vi.stubGlobal('fetch', fetchMock)
  fetchMock.mockReset()
  resetStudioSessionForTests()
})

afterEach(() => {
  setHostKindForTests(null)
  vi.unstubAllGlobals()
})

describe('StudioSignInGate', () => {
  it('shows the app straight away outside Studio, without asking for a session', () => {
    render(<StudioSignInGate>app</StudioSignInGate>)
    expect(screen.getByText('app')).toBeInTheDocument()
    expect(fetchMock).not.toHaveBeenCalled()
  })

  it('shows Sign in with Google, linking to the server sign-in, when nobody is signed in', async () => {
    setHostKindForTests('web')
    fetchMock.mockResolvedValueOnce(sessionAnswer({ signedIn: false, loginUrl: '/auth/login?return_to=/' }))
    render(<StudioSignInGate>app</StudioSignInGate>)
    expect(screen.getByRole('status')).toHaveTextContent('Opening Graphrt Studio')
    const signIn = await screen.findByRole('link', { name: 'Sign in with Google' })
    expect(signIn).toHaveAttribute('href', '/auth/login?return_to=/')
    expect(screen.getByRole('heading', { name: 'Sign in to Graphrt Studio' })).toBeInTheDocument()
    expect(screen.getByRole('heading', { name: 'What Studio is for' })).toBeInTheDocument()
    expect(screen.getByRole('img', { name: 'Example: answering customer email' })).toBeInTheDocument()
    expect(screen.getAllByRole('listitem')).toHaveLength(3)
    expect(screen.queryByText('app')).not.toBeInTheDocument()
    expect(fetchMock).toHaveBeenCalledWith('/session', expect.objectContaining({ credentials: 'same-origin' }))
  })

  it('shows the app once signed in, and the sign-in again when the session ends', async () => {
    setHostKindForTests('web')
    fetchMock.mockResolvedValueOnce(sessionAnswer({ signedIn: true, csrfToken: 't', user: { name: 'Ayu', email: 'ayu@example.com' }, loginUrl: '/auth/login' }))
    render(<StudioSignInGate>app</StudioSignInGate>)
    expect(await screen.findByText('app')).toBeInTheDocument()

    fetchMock.mockResolvedValueOnce(sessionAnswer({ signedIn: false, loginUrl: '/auth/login' }))
    await act(async () => reportStudioSignedOut())
    expect(await screen.findByRole('link', { name: 'Sign in with Google' })).toBeInTheDocument()
    expect(screen.getByText('You were signed out. Sign in again to keep working.')).toBeInTheDocument()
  })

  it('says when the server cannot be reached and tries again', async () => {
    setHostKindForTests('web')
    fetchMock.mockResolvedValueOnce(new Response('', { status: 503 }))
    render(<StudioSignInGate>app</StudioSignInGate>)
    expect(await screen.findByRole('alert')).toHaveTextContent('Could not reach the Studio server: The server could not check the sign-in (HTTP 503)')

    fetchMock.mockResolvedValueOnce(sessionAnswer({ signedIn: true, csrfToken: 't', loginUrl: '/auth/login' }))
    await userEvent.click(screen.getByRole('button', { name: 'Try again' }))
    expect(await screen.findByText('app')).toBeInTheDocument()
  })
})
