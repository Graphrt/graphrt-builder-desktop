import { act, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { MemoryRouter, useLocation } from 'react-router-dom'
import { publishSampleNotification, resetSampleNotifications, sampleNotificationsBackend } from '@/api/sampleBackend/notifications'
import { LocaleRoot } from '@/i18n/LocaleRoot'
import { NotificationBell } from './NotificationBell'

function CurrentLocation() {
  const location = useLocation()
  return <output aria-label="Current location">{`${location.pathname}${location.search}`}</output>
}

function renderBell() {
  return render(
    <LocaleRoot>
      <MemoryRouter initialEntries={['/home']}>
        <NotificationBell />
        <CurrentLocation />
      </MemoryRouter>
    </LocaleRoot>,
  )
}

describe('NotificationBell', () => {
  beforeEach(() => resetSampleNotifications())

  it('shows how many notifications are unread', async () => {
    renderBell()
    const bell = await screen.findByRole('button', { name: 'Notifications, 2 unread' })
    expect(bell).toHaveAttribute('title', 'Notifications, 2 unread')
    // A dot, not a number that would cover the bell; the number is in the label and the panel.
    expect(screen.getByTestId('unread-dot')).toBeEmptyDOMElement()
    fireEvent.click(bell)
    expect(await screen.findByRole('dialog', { name: 'Notifications' })).toHaveTextContent('2 unread')
  })

  it('shows no dot when everything is read', async () => {
    await sampleNotificationsBackend.markAllNotificationsRead()
    renderBell()
    await screen.findByRole('button', { name: 'Notifications' })
    expect(screen.queryByTestId('unread-dot')).not.toBeInTheDocument()
  })

  it('lists them newest first with the unread ones marked', async () => {
    renderBell()
    fireEvent.click(await screen.findByRole('button', { name: /Notifications, 2 unread/ }))
    const dialog = await screen.findByRole('dialog', { name: 'Notifications' })
    expect(await screen.findByText('Maps leads to WhatsApp needs your approval')).toBeInTheDocument()
    expect(dialog).toHaveTextContent('Morning email digest failed')
    expect(dialog).toHaveTextContent('Unread: Maps leads to WhatsApp needs your approval')
    expect(dialog).not.toHaveTextContent('Unread: Graphrt credit is running low')
  })

  it('marks one as read and opens what it is about when it is clicked', async () => {
    renderBell()
    fireEvent.click(await screen.findByRole('button', { name: /Notifications, 2 unread/ }))
    fireEvent.click(await screen.findByText('Maps leads to WhatsApp needs your approval'))
    expect(screen.getByLabelText('Current location')).toHaveTextContent('/agents/maps-leads/test?runId=run-1')
    expect(await screen.findByRole('button', { name: 'Notifications, 1 unread' })).toBeInTheDocument()
    expect(await sampleNotificationsBackend.getUnreadNotificationCount()).toBe(1)
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
  })

  it('marks everything as read', async () => {
    renderBell()
    fireEvent.click(await screen.findByRole('button', { name: /Notifications, 2 unread/ }))
    fireEvent.click(await screen.findByRole('button', { name: 'Mark all as read' }))
    expect(await screen.findByRole('button', { name: 'Notifications' })).toBeInTheDocument()
    expect(await sampleNotificationsBackend.getUnreadNotificationCount()).toBe(0)
  })

  it('takes a new notification at once, without reloading', async () => {
    renderBell()
    fireEvent.click(await screen.findByRole('button', { name: /Notifications, 2 unread/ }))
    await screen.findByText('Morning email digest failed')
    act(() => {
      publishSampleNotification({ kind: 'deploy', severity: 'success', title: 'Catering assistant is online', body: '', target: { kind: 'none' } })
    })
    expect(await screen.findByText('Catering assistant is online')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Notifications, 3 unread' })).toBeInTheDocument()
  })

  it('clears what was read and keeps the unread ones', async () => {
    renderBell()
    fireEvent.click(await screen.findByRole('button', { name: /Notifications, 2 unread/ }))
    fireEvent.click(await screen.findByRole('button', { name: 'Clear read' }))
    await waitFor(() => expect(screen.queryByText('Graphrt credit is running low')).not.toBeInTheDocument())
    expect(screen.getByText('Morning email digest failed')).toBeInTheDocument()
  })

  it('says so when there is nothing yet', async () => {
    await sampleNotificationsBackend.markAllNotificationsRead()
    await sampleNotificationsBackend.clearReadNotifications()
    renderBell()
    fireEvent.click(await screen.findByRole('button', { name: 'Notifications' }))
    expect(await screen.findByText(/Nothing yet/)).toBeInTheDocument()
  })

  it('closes on Escape', async () => {
    renderBell()
    fireEvent.click(await screen.findByRole('button', { name: /Notifications, 2 unread/ }))
    fireEvent.keyDown(await screen.findByRole('dialog'), { key: 'Escape' })
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
  })
})
