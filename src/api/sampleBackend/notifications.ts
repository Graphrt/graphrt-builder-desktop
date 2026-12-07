import type { AppNotification, KindPreference, NotificationEventPayload, NotificationKind, NotificationPreferences } from '../notificationTypes'
import { notificationKinds } from '../notificationTypes'
import { respondWith } from './sampleResponse'

/**
 * Sample notification center for the browser preview and tests: a few rows to look at,
 * the same unread and read rules as the backend, kept in module memory.
 */

const minuteMs = 60_000

function ago(minutes: number): string {
  return new Date(Date.now() - minutes * minuteMs).toISOString()
}

function createSampleNotifications(): AppNotification[] {
  return [
    { id: 'n1', kind: 'approval_needed', severity: 'warning', title: 'Maps leads to WhatsApp needs your approval', body: '3 items are waiting for you. Click to review them', target: { kind: 'run', agentId: 'maps-leads', runId: 'run-1' }, createdAt: ago(4), isRead: false },
    { id: 'n2', kind: 'run_failed', severity: 'error', title: 'Morning email digest failed', body: 'Gmail said the sign-in expired', target: { kind: 'run', agentId: 'maps-leads', runId: 'run-2' }, createdAt: ago(55), isRead: false },
    { id: 'n3', kind: 'credit', severity: 'warning', title: 'Graphrt credit is running low', body: 'Rp 12,500 left. Top up so your agents keep running.', target: { kind: 'models' }, createdAt: ago(180), isRead: true },
    { id: 'n4', kind: 'change', severity: 'info', title: 'Ayu changed Catering assistant', body: 'Open it to see what is new.', target: { kind: 'agent', agentId: 'catering-assistant' }, createdAt: ago(60 * 26), isRead: true },
  ]
}

function createDefaultPreferences(): NotificationPreferences {
  const outsideByDefault: readonly NotificationKind[] = ['approval_needed', 'run_failed', 'credit', 'app_update', 'deploy', 'problem']
  return { kinds: notificationKinds.map((kind) => ({ kind, inbox: true, system: outsideByDefault.includes(kind) })) }
}

let stored = createSampleNotifications()
let preferences = createDefaultPreferences()
const listeners = new Set<(payload: NotificationEventPayload) => void>()

function unreadCount(): number {
  return stored.filter((notification) => !notification.isRead).length
}

function announce(added: AppNotification | null): void {
  const payload: NotificationEventPayload = { unreadCount: unreadCount(), added }
  for (const listener of listeners) listener(payload)
}

export function resetSampleNotifications(): void {
  stored = createSampleNotifications()
  preferences = createDefaultPreferences()
}

/** Makes a notification as if the backend had published it (for tests and the preview). */
export function publishSampleNotification(notification: Omit<AppNotification, 'id' | 'createdAt' | 'isRead'>): AppNotification {
  const made: AppNotification = { ...notification, id: `n${stored.length + 1}-${Date.now()}`, createdAt: new Date().toISOString(), isRead: false }
  stored = [made, ...stored]
  announce(made)
  return made
}

export const sampleNotificationsBackend = {
  listNotifications: (onlyUnread: boolean, limit: number) => respondWith(() => stored.filter((notification) => !onlyUnread || !notification.isRead).slice(0, limit)),
  getUnreadNotificationCount: () => respondWith(unreadCount),
  markNotificationsRead: (ids: string[]) =>
    respondWith(() => {
      stored = stored.map((notification) => (ids.includes(notification.id) ? { ...notification, isRead: true } : notification))
      announce(null)
      return unreadCount()
    }),
  markAllNotificationsRead: () =>
    respondWith(() => {
      stored = stored.map((notification) => ({ ...notification, isRead: true }))
      announce(null)
      return 0
    }),
  clearReadNotifications: () =>
    respondWith(() => {
      stored = stored.filter((notification) => !notification.isRead)
      announce(null)
      return unreadCount()
    }),
  getNotificationPreferences: () => respondWith(() => ({ kinds: preferences.kinds.map((entry) => ({ ...entry })) })),
  setNotificationPreference: (kind: NotificationKind, inbox: boolean, system: boolean) =>
    respondWith(() => {
      const changed: KindPreference = { kind, inbox, system }
      preferences = { kinds: preferences.kinds.map((entry) => (entry.kind === kind ? changed : entry)) }
      return { kinds: preferences.kinds.map((entry) => ({ ...entry })) }
    }),
  sendTestNotification: () => respondWith(() => 1),
  subscribe(listener: (payload: NotificationEventPayload) => void): () => void {
    listeners.add(listener)
    return () => listeners.delete(listener)
  },
}
