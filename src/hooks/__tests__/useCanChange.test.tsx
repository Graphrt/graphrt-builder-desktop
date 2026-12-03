import { act, render, screen } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { Sidebar } from '@/components/layout/Sidebar'
import { MemoryRouter } from 'react-router-dom'
import { setHostKindForTests } from '@/host'
import { refreshStudioSession, resetStudioSessionForTests } from '@/host/webSession'
import { resetCanChangeForTests, useCanChange } from '../useCanChange'

function Probe({ agentId }: { agentId?: string }) {
  const { canChange, reason } = useCanChange(agentId)
  return <p>{canChange ? 'may change' : `view only: ${reason}`}</p>
}

const fetchMock = vi.fn<typeof fetch>()

function session(role: 'viewer' | 'operator' | 'owner', csrfToken: string): Response {
  return new Response(JSON.stringify({ signedIn: true, csrfToken, role, user: { name: 'Ayu', email: 'ayu@example.com' }, loginUrl: '/auth/login' }), { status: 200, headers: { 'Content-Type': 'application/json' } })
}

describe('useCanChange in Graphrt Studio', () => {
  beforeEach(() => {
    vi.stubGlobal('fetch', fetchMock)
    fetchMock.mockReset()
    vi.stubGlobal(
      'EventSource',
      class {
        addEventListener() {}
        removeEventListener() {}
        close() {}
      },
    )
    resetStudioSessionForTests()
    resetCanChangeForTests()
    setHostKindForTests('web')
  })
  afterEach(() => {
    setHostKindForTests(null)
    vi.unstubAllGlobals()
  })

  it('turns New agent off for a viewer, with the reason, and back on when the role changes', async () => {
    let role: 'viewer' | 'operator' = 'viewer'
    // The Sidebar asks other things too: answer /session by the current role, anything else with an empty list.
    fetchMock.mockImplementation(async (url) => (String(url) === '/session' ? session(role, role === 'viewer' ? 'c1' : 'c2') : new Response('[]', { status: 200 })))
    render(
      <MemoryRouter>
        <Sidebar />
      </MemoryRouter>,
    )
    await vi.waitFor(() => expect(screen.getByRole('link', { name: 'New agent' })).toHaveAttribute('aria-disabled', 'true'))
    expect(screen.getByRole('link', { name: 'New agent' })).toHaveAttribute('title', expect.stringContaining('change access'))

    role = 'operator'
    await act(async () => {
      await refreshStudioSession()
    })
    expect(screen.getByRole('link', { name: 'New agent' })).not.toHaveAttribute('aria-disabled')
  })

  it('lets owners and operators change', async () => {
    fetchMock.mockResolvedValue(session('operator', 'c1'))
    render(<Probe />)
    await act(async () => {
      await Promise.resolve()
    })
    expect(screen.getByText('may change')).toBeInTheDocument()
  })
})

describe('useCanChange on the desktop', () => {
  beforeEach(() => resetCanChangeForTests())

  it('always lets the one owner change, with no network call', () => {
    render(<Probe agentId="maps-leads" />)
    expect(screen.getByText('may change')).toBeInTheDocument()
  })
})
