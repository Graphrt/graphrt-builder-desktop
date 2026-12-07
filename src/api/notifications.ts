import { callBackend, hasRealBackend, listenToBackend } from './client'
import { sampleNotificationsBackend } from './sampleBackend/notifications'
import type { AppNotification, NotificationEventPayload, NotificationKind, NotificationPreferences } from './notificationTypes'

/** The notification center: the bell's list and unread number, and Settings > Notifications. */

/** Event the backend sends when a notification came, or the unread number changed. */
export const NOTIFICATION_EVENT = 'notification'

/** Event the desktop sends when a system notification is clicked; payload: a `NotificationTarget`. */
export const OPEN_NOTIFICATION_EVENT = 'open-notification'

const isSample = () => __SAMPLE_BACKEND__ && !hasRealBackend()

/** The newest notifications, newest first. */
export function listNotifications(onlyUnread = false, limit = 50): Promise<AppNotification[]> {
  if (isSample()) return sampleNotificationsBackend.listNotifications(onlyUnread, limit)
  return callBackend('list_notifications', { onlyUnread, limit })
}

/** The number on the bell. */
export function getUnreadNotificationCount(): Promise<number> {
  if (isSample()) return sampleNotificationsBackend.getUnreadNotificationCount()
  return callBackend('get_unread_notification_count')
}

/** Marks these as read; resolves to the unread number that is left. */
export function markNotificationsRead(ids: string[]): Promise<number> {
  if (isSample()) return sampleNotificationsBackend.markNotificationsRead(ids)
  return callBackend('mark_notifications_read', { ids })
}

/** Marks everything as read; resolves to the unread number (0). */
export function markAllNotificationsRead(): Promise<number> {
  if (isSample()) return sampleNotificationsBackend.markAllNotificationsRead()
  return callBackend('mark_all_notifications_read')
}

/** Removes what was read; resolves to the unread number that is left. */
export function clearReadNotifications(): Promise<number> {
  if (isSample()) return sampleNotificationsBackend.clearReadNotifications()
  return callBackend('clear_read_notifications')
}

/** What each kind does: in the bell, and outside the app. */
export function getNotificationPreferences(): Promise<NotificationPreferences> {
  if (isSample()) return sampleNotificationsBackend.getNotificationPreferences()
  return callBackend('get_notification_preferences')
}

/** Changes one kind; resolves to all choices. */
export function setNotificationPreference(kind: NotificationKind, inbox: boolean, system: boolean): Promise<NotificationPreferences> {
  if (isSample()) return sampleNotificationsBackend.setNotificationPreference(kind, inbox, system)
  return callBackend('set_notification_preference', { kind, inbox, system })
}

/** Sends a test notification outside the app; resolves to how many ways outside the app exist (0: none). */
export function sendTestNotification(): Promise<number> {
  if (isSample()) return sampleNotificationsBackend.sendTestNotification()
  return callBackend('send_test_notification')
}

/** Calls `onChange` when a notification came or the unread number changed. Returns an unsubscribe function. */
export function subscribeToNotifications(onChange: (payload: NotificationEventPayload) => void): Promise<() => void> {
  if (isSample()) return Promise.resolve(sampleNotificationsBackend.subscribe(onChange))
  return listenToBackend(NOTIFICATION_EVENT, onChange)
}
