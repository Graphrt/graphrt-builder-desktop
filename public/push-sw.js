// Shows the push notifications of Graphrt Studio, also while no tab is open. The server sends
// the notification as JSON: { title, body, target } (target: what the click opens).
self.addEventListener('push', (event) => {
  let data = {}
  try {
    data = event.data ? event.data.json() : {}
  } catch {
    data = { title: 'graphrt', body: event.data ? event.data.text() : '' }
  }
  const title = typeof data.title === 'string' && data.title ? data.title : 'graphrt'
  event.waitUntil(
    self.registration.showNotification(title, {
      body: typeof data.body === 'string' ? data.body : '',
      icon: '/favicon-32.png',
      tag: typeof data.id === 'string' ? data.id : undefined,
      data: { target: data.target ?? { kind: 'none' } },
    }),
  )
})

// A click brings a Studio tab forward and tells it what to open; with no tab it opens one that
// reads `?notification=` once (`useOpenNotificationNavigation`).
self.addEventListener('notificationclick', (event) => {
  event.notification.close()
  const target = (event.notification.data && event.notification.data.target) || { kind: 'none' }
  event.waitUntil(
    (async () => {
      const windows = await self.clients.matchAll({ type: 'window', includeUncontrolled: true })
      const open = windows.find((client) => 'focus' in client)
      if (open) {
        await open.focus()
        open.postMessage({ type: 'open-notification', target })
        return
      }
      await self.clients.openWindow('/?notification=' + encodeURIComponent(JSON.stringify(target)))
    })(),
  )
})
