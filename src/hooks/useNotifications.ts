import { useCallback, useEffect, useRef, useState } from 'react'
import {
  clearReadNotifications,
  getUnreadNotificationCount,
  listNotifications,
  markAllNotificationsRead,
  markNotificationsRead,
  subscribeToNotifications,
} from '@/api/notifications'
import type { AppNotification, NotificationEventPayload } from '@/api/notificationTypes'
import { describeError } from '@/lib/agentDisplay'

/** How many notifications the bell lists. */
const LISTED_NOTIFICATIONS = 50

export interface NotificationCenterState {
  /** The number on the bell. Loaded on mount and kept current by the backend's events. */
  unreadCount: number
  /** The list, newest first; null until it has loaded (it loads while the panel is open). */
  notifications: AppNotification[] | null
  loadError: string | null
  reload: () => Promise<void>
  /** Marks one as read, at once on screen. */
  markRead: (id: string) => Promise<void>
  markAllRead: () => Promise<void>
  clearRead: () => Promise<void>
}

/** Puts `added` first, replacing the row it repeats (a deduplicated notification keeps its id). */
export function withAddedNotification(list: AppNotification[], added: AppNotification): AppNotification[] {
  return [added, ...list.filter((notification) => notification.id !== added.id)].slice(0, LISTED_NOTIFICATIONS)
}

/**
 * The bell's data: the unread number always, the list while `isOpen`. The backend announces every
 * change (also changes made in another window, or by a teammate's save), so nothing polls.
 *
 * @param isOpen - Whether the list is on screen (boolean)
 * @returns The state and the actions on it (NotificationCenterState)
 */
export function useNotificationCenter(isOpen: boolean): NotificationCenterState {
  const [unreadCount, setUnreadCount] = useState(0)
  const [notifications, setNotifications] = useState<AppNotification[] | null>(null)
  const [loadError, setLoadError] = useState<string | null>(null)
  const isOpenRef = useRef(isOpen)
  isOpenRef.current = isOpen
  const isMountedRef = useRef(true)

  useEffect(() => {
    isMountedRef.current = true
    return () => {
      isMountedRef.current = false
    }
  }, [])

  const reload = useCallback(async () => {
    try {
      const loaded = await listNotifications(false, LISTED_NOTIFICATIONS)
      if (!isMountedRef.current) return
      setNotifications(loaded)
      setLoadError(null)
    } catch (error) {
      if (isMountedRef.current) setLoadError(describeError(error))
    }
  }, [])

  useEffect(() => {
    getUnreadNotificationCount()
      .then((count) => isMountedRef.current && setUnreadCount(count))
      .catch((error: unknown) => console.warn('Could not count unread notifications', error))
  }, [])

  useEffect(() => {
    let isSubscribed = true
    let unsubscribe: (() => void) | null = null
    const onChange = (payload: NotificationEventPayload) => {
      setUnreadCount(payload.unreadCount)
      const { added } = payload
      if (added) setNotifications((current) => (current ? withAddedNotification(current, added) : current))
      else if (isOpenRef.current) void reload()
      else setNotifications(null)
    }
    subscribeToNotifications(onChange)
      .then((stop) => {
        if (isSubscribed) unsubscribe = stop
        else stop()
      })
      .catch((error: unknown) => console.warn('Could not follow notifications', error))
    return () => {
      isSubscribed = false
      unsubscribe?.()
    }
  }, [reload])

  useEffect(() => {
    if (isOpen) void reload()
  }, [isOpen, reload])

  const markRead = useCallback(async (id: string) => {
    setNotifications((current) => current?.map((notification) => (notification.id === id ? { ...notification, isRead: true } : notification)) ?? current)
    try {
      const remaining = await markNotificationsRead([id])
      if (isMountedRef.current) setUnreadCount(remaining)
    } catch (error) {
      console.warn('Could not mark a notification as read', error)
    }
  }, [])

  const markAllRead = useCallback(async () => {
    setNotifications((current) => current?.map((notification) => ({ ...notification, isRead: true })) ?? current)
    try {
      await markAllNotificationsRead()
      if (isMountedRef.current) setUnreadCount(0)
    } catch (error) {
      console.warn('Could not mark notifications as read', error)
      await reload()
    }
  }, [reload])

  const clearRead = useCallback(async () => {
    try {
      const remaining = await clearReadNotifications()
      if (isMountedRef.current) setUnreadCount(remaining)
    } catch (error) {
      console.warn('Could not clear notifications', error)
    }
    await reload()
  }, [reload])

  return { unreadCount, notifications, loadError, reload, markRead, markAllRead, clearRead }
}
