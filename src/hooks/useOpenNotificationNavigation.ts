import { useEffect } from 'react'
import { useNavigate } from 'react-router-dom'
import { subscribeToOpenNotificationRequests } from '@/api/appSettings'
import { isNotificationTarget, pathForNotificationTarget } from '@/lib/notificationTarget'

/**
 * Opens what a clicked system notification is about ("needs your approval", "failed", "credit is
 * low"...): the backend shows the window and sends `open-notification` with the target, this
 * navigates to its screen. Mount once, inside the router.
 */
export function useOpenNotificationNavigation(): void {
  const navigate = useNavigate()
  useEffect(() => {
    let isSubscribed = true
    let unsubscribe: (() => void) | null = null
    void subscribeToOpenNotificationRequests((target) => {
      const path = pathForNotificationTarget(target)
      if (path) navigate(path)
    }).then((stopListening) => {
      if (isSubscribed) unsubscribe = stopListening
      else stopListening()
    })
    return () => {
      isSubscribed = false
      unsubscribe?.()
    }
  }, [navigate])

  // Graphrt Studio: a browser push clicked while no tab was open arrives as `?notification=`, and
  // while a tab was open as a message of the service worker.
  useEffect(() => {
    const open = (target: unknown) => {
      if (!isNotificationTarget(target)) return
      const path = pathForNotificationTarget(target)
      if (path) navigate(path)
    }
    const parameter = new URLSearchParams(window.location.search).get('notification')
    if (parameter) {
      try {
        open(JSON.parse(parameter) as unknown)
      } catch {
        // Not something this app made: ignore it.
      }
      window.history.replaceState(null, '', window.location.pathname + window.location.hash)
    }
    if (!('serviceWorker' in navigator)) return
    const onMessage = (event: MessageEvent) => {
      const data: unknown = event.data
      if (typeof data === 'object' && data !== null && (data as { type?: unknown }).type === 'open-notification') open((data as { target?: unknown }).target)
    }
    navigator.serviceWorker.addEventListener('message', onMessage)
    return () => navigator.serviceWorker.removeEventListener('message', onMessage)
  }, [navigate])
}

/** Renders nothing; lets `main.tsx` mount {@link useOpenNotificationNavigation} inside the router. */
export function OpenNotificationNavigation(): null {
  useOpenNotificationNavigation()
  return null
}
