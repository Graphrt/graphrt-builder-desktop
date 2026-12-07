import { act, render, screen, waitFor } from '@testing-library/react'
import { MemoryRouter, useLocation } from 'react-router-dom'
import type { NotificationTarget } from '@/api/notificationTypes'
import { OpenNotificationNavigation } from '../useOpenNotificationNavigation'

const listeners: Array<(target: NotificationTarget) => void> = []
const unsubscribe = vi.fn()

vi.mock('@/api/appSettings', () => ({
  subscribeToOpenNotificationRequests: (onOpen: (target: NotificationTarget) => void) => {
    listeners.push(onOpen)
    return Promise.resolve(unsubscribe)
  },
}))

function CurrentLocation() {
  const location = useLocation()
  return <output aria-label="Current location">{`${location.pathname}${location.search}`}</output>
}

function renderNavigation() {
  return render(
    <MemoryRouter initialEntries={['/home']}>
      <OpenNotificationNavigation />
      <CurrentLocation />
    </MemoryRouter>,
  )
}

describe('OpenNotificationNavigation', () => {
  beforeEach(() => {
    listeners.length = 0
    unsubscribe.mockClear()
  })

  it('opens the run of a clicked notification and stops listening on unmount', async () => {
    const { unmount } = renderNavigation()
    await waitFor(() => expect(listeners).toHaveLength(1))
    act(() => listeners[0]({ kind: 'run', runId: 'run-7', agentId: 'maps-leads' }))
    expect(screen.getByLabelText('Current location')).toHaveTextContent('/agents/maps-leads/test?runId=run-7')
    unmount()
    expect(unsubscribe).toHaveBeenCalled()
  })

  it('stays where it is for a notification that only informs', async () => {
    renderNavigation()
    await waitFor(() => expect(listeners).toHaveLength(1))
    act(() => listeners[0]({ kind: 'none' }))
    expect(screen.getByLabelText('Current location')).toHaveTextContent('/home')
  })

  it('opens what a browser push handed over in the address, once, and ignores nonsense', async () => {
    window.history.replaceState(null, '', '/?notification=' + encodeURIComponent(JSON.stringify({ kind: 'inbox' })))
    renderNavigation()
    await waitFor(() => expect(screen.getByLabelText('Current location')).toHaveTextContent('/inbox'))
    expect(window.location.search).toBe('')
    window.history.replaceState(null, '', '/?notification=' + encodeURIComponent('{"kind":"rm -rf"}'))
    renderNavigation()
    expect(window.location.search).toBe('')
  })
})
