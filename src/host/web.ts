import type { Host, HostPush, ProgressChannel, PushState } from './types'
import { uploadAll, uploadFolderFiles } from './webUpload'
import { csrfToken, lastStudioSession, refreshStudioSession, reportStudioSignedOut } from './webSession'

/**
 * Graphrt Studio in a browser: the team's builder server answers over HTTP on the same origin.
 *
 * - Commands: `POST /rpc/{command}` with the same JSON arguments as the Tauri `invoke`; the
 *   answer is the result, or `{code, message, details}` (the backend error) with a non-2xx status.
 * - Events: one Server-Sent Events stream, `GET /events`, with `event: <Tauri event name>`.
 * - Progress channels: `GET /channels/{id}` (SSE, `message` events then `end`); the id is made
 *   here and goes in the command arguments as `{"__channel": "<id>"}` instead of a Tauri Channel.
 * - Files: `POST /files` (multipart, one file in field `file`) answers `{paths: [path]}`; `GET /files?path=`
 *   downloads a file the server wrote for this session.
 * - Session: an httpOnly cookie, plus `X-CSRF-Token` from `GET /session` (`./webSession.ts`).
 */

/** What every request and stream carries: the session cookie of this origin. */
const sameOrigin: RequestCredentials = 'same-origin'

/** How long a finished command waits for its channel's `end` before closing it anyway. */
const channelDrainMilliseconds = 2_000

function unavailable(what: string): Error {
  return new Error(`${what} is not available in Graphrt Studio`)
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null
}

async function readJson(response: Response): Promise<unknown> {
  const text = await response.text()
  if (text.length === 0) return null
  try {
    return JSON.parse(text) as unknown
  } catch {
    return text
  }
}

/**
 * Turns a failed response into what `toBackendError` reads: the server's `{code, message}` when
 * it sent one, otherwise an `internal` error naming the status.
 */
function errorFromResponse(status: number, body: unknown): unknown {
  if (isRecord(body) && typeof body.code === 'string' && typeof body.message === 'string') return body
  const text = typeof body === 'string' && body.length > 0 ? `: ${body.slice(0, 200)}` : ''
  return { code: status === 401 ? 'unauthenticated' : 'internal', message: `The Studio server answered HTTP ${status}${text}` }
}

/** The server's answer when this page's CSRF token no longer fits its session cookie (sign-in changed in another tab). */
function isStaleCsrfAnswer(status: number, body: unknown): boolean {
  return status === 403 && isRecord(body) && body.code === 'forbidden' && typeof body.message === 'string' && body.message.includes('did not come from this Studio page')
}

async function sendOnce(url: string, init: RequestInit): Promise<{ response: Response; body: unknown }> {
  let response: Response
  try {
    response = await fetch(url, { ...init, credentials: sameOrigin, headers: { ...init.headers, 'X-CSRF-Token': await csrfToken() } })
  } catch (networkError) {
    const reason = networkError instanceof Error ? networkError.message : String(networkError)
    throw { code: 'internal', message: `Could not reach the Studio server: ${reason}` }
  }
  return { response, body: await readJson(response) }
}

/**
 * One request. When the server says the token of this page is stale (the person signed in
 * again in another tab of this browser), the page asks `/session` for the current one and
 * repeats the request once, so the screen keeps working instead of asking for a reload.
 */
async function send(url: string, init: RequestInit): Promise<unknown> {
  let { response, body } = await sendOnce(url, init)
  if (isStaleCsrfAnswer(response.status, body)) {
    const staleToken = lastStudioSession()?.csrfToken
    const session = await refreshStudioSession().catch(() => null)
    if (session?.signedIn && session.csrfToken && session.csrfToken !== staleToken) ({ response, body } = await sendOnce(url, init))
  }
  if (response.status === 401) reportStudioSignedOut()
  if (!response.ok) throw errorFromResponse(response.status, body)
  return body
}

// ── Events: one shared stream, one listener per subscription ──

let eventStream: EventSource | null = null
let eventSubscriptionCount = 0

function openEventStream(): EventSource {
  eventStream ??= new EventSource('/events', { withCredentials: true })
  return eventStream
}

function releaseEventStream(): void {
  eventSubscriptionCount -= 1
  if (eventSubscriptionCount > 0 || !eventStream) return
  eventStream.close()
  eventStream = null
}

function parseEventData(data: unknown): unknown {
  if (typeof data !== 'string') return data
  try {
    return JSON.parse(data) as unknown
  } catch {
    return data
  }
}

// ── Progress channels ──

/** A progress channel of this page: its own SSE stream, closed once the command is done. */
class WebProgressChannel<Message> implements ProgressChannel<Message> {
  readonly id: number
  onmessage: (message: Message) => void
  private readonly stream: EventSource
  private ended = false
  private readonly endWaiters: Array<() => void> = []

  constructor(id: number, onMessage: (message: Message) => void) {
    this.id = id
    this.onmessage = onMessage
    this.stream = new EventSource(`/channels/${id}`, { withCredentials: true })
    this.stream.addEventListener('message', (event) => this.onmessage(parseEventData(event.data) as Message))
    this.stream.addEventListener('end', () => this.close())
  }

  /** How the channel travels in the command arguments. */
  toJSON(): { __channel: string } {
    return { __channel: String(this.id) }
  }

  close(): void {
    if (this.ended) return
    this.ended = true
    this.stream.close()
    for (const resolve of this.endWaiters.splice(0)) resolve()
  }

  /** Waits for the server's `end` (late messages still arrive), then closes. */
  async closeAfterDrain(): Promise<void> {
    if (this.ended) return
    await new Promise<void>((resolve) => {
      this.endWaiters.push(resolve)
      setTimeout(() => this.close(), channelDrainMilliseconds)
    })
  }
}

function newChannelId(): number {
  // 48 random bits: unguessable within a session and still a safe integer.
  const [high, low] = crypto.getRandomValues(new Uint32Array(2))
  return (high & 0xffff) * 0x1_0000_0000 + low
}

function channelsIn(commandArguments: Record<string, unknown> | undefined): WebProgressChannel<unknown>[] {
  if (!commandArguments) return []
  return Object.values(commandArguments).filter((value): value is WebProgressChannel<unknown> => value instanceof WebProgressChannel)
}

// ── Uploads ──

/**
 * The paths of an answer of `POST /files`: `{paths: string[]}` as the contract has it, or a
 * single `{path}` from an older server.
 */
export function uploadedPaths(body: unknown): string[] {
  if (!isRecord(body)) return []
  if (Array.isArray(body.paths)) {
    return body.paths.every((path): path is string => typeof path === 'string' && path.length > 0) ? body.paths : []
  }
  return typeof body.path === 'string' && body.path.length > 0 ? [body.path] : []
}

// ── Downloads ──

/** The address that downloads `path`, a file the server wrote for this session. */
export function downloadUrl(path: string): string {
  return `/files?path=${encodeURIComponent(path)}`
}

function lastSegment(path: string): string {
  return path.split(/[\\/]/).filter(Boolean).pop() ?? path
}

// ── Browser push ──

/** The service worker that shows pushes (`public/push-sw.js`). */
const pushWorkerPath = '/push-sw.js'

/** A push key is sent as URL-safe base64; the browser wants bytes. */
function keyBytes(base64Url: string): Uint8Array<ArrayBuffer> {
  const padded = base64Url.replace(/-/g, '+').replace(/_/g, '/').padEnd(Math.ceil(base64Url.length / 4) * 4, '=')
  const raw = atob(padded)
  const bytes = new Uint8Array(new ArrayBuffer(raw.length))
  for (let index = 0; index < raw.length; index += 1) bytes[index] = raw.charCodeAt(index)
  return bytes
}

async function serverPushKey(): Promise<string | null> {
  try {
    const body = await send('/push/key', { method: 'GET', headers: { Accept: 'application/json' } })
    return isRecord(body) && typeof body.publicKey === 'string' && body.publicKey.length > 0 ? body.publicKey : null
  } catch {
    return null
  }
}

function isPushSupported(): boolean {
  return 'serviceWorker' in navigator && 'PushManager' in window && 'Notification' in window
}

async function currentSubscription(): Promise<PushSubscription | null> {
  const registration = await navigator.serviceWorker.getRegistration(pushWorkerPath)
  return registration ? registration.pushManager.getSubscription() : null
}

const webPush: HostPush = {
  async state(): Promise<PushState> {
    if (!isPushSupported()) return 'unsupported'
    if (!window.isSecureContext) return 'insecure'
    if (Notification.permission === 'denied') return 'blocked'
    if ((await currentSubscription()) !== null) return 'on'
    return (await serverPushKey()) === null ? 'server_off' : 'off'
  },

  async enable(): Promise<void> {
    const publicKey = await serverPushKey()
    if (publicKey === null) throw new Error('push is not set up on this server')
    if ((await Notification.requestPermission()) !== 'granted') throw new Error('the browser did not allow notifications')
    const registration = await navigator.serviceWorker.register(pushWorkerPath)
    await navigator.serviceWorker.ready
    const subscription =
      (await registration.pushManager.getSubscription()) ??
      (await registration.pushManager.subscribe({ userVisibleOnly: true, applicationServerKey: keyBytes(publicKey) }))
    await send('/push/subscribe', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json', Accept: 'application/json' },
      body: JSON.stringify(subscription.toJSON()),
    })
  },

  async disable(): Promise<void> {
    const subscription = await currentSubscription()
    if (!subscription) return
    await send('/push/unsubscribe', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json', Accept: 'application/json' },
      body: JSON.stringify({ endpoint: subscription.endpoint }),
    })
    await subscription.unsubscribe()
  },
}

export const webHost: Host = {
  kind: 'web',
  capabilities: {
    nativeFileDialogs: false,
    windowFileDrop: false,
    fileUploads: true,
    updater: false,
    localModels: false,
    localCli: false,
    localPlugins: false,
    phoneAccess: false,
    osKeyring: false,
    cloudDeploy: false,
    backgroundRunner: false,
    teamServerSettings: false,
    localDataFolder: false,
    knowledgeBases: true,
    teamCollaboration: true,
    publishAsApi: true,
  },

  async invoke<Result>(command: string, commandArguments?: Record<string, unknown>): Promise<Result> {
    const channels = channelsIn(commandArguments)
    try {
      const body = await send(`/rpc/${encodeURIComponent(command)}`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json', Accept: 'application/json' },
        body: JSON.stringify(commandArguments ?? {}),
      })
      return body as Result
    } finally {
      await Promise.all(channels.map((channel) => channel.closeAfterDrain()))
    }
  },

  async listen<Payload>(eventName: string, onPayload: (payload: Payload) => void): Promise<() => void> {
    const stream = openEventStream()
    eventSubscriptionCount += 1
    const listener = (event: MessageEvent) => onPayload(parseEventData(event.data) as Payload)
    stream.addEventListener(eventName, listener)
    let subscribed = true
    return () => {
      if (!subscribed) return
      subscribed = false
      stream.removeEventListener(eventName, listener)
      releaseEventStream()
    }
  },

  async createProgressChannel<Message>(onMessage: (message: Message) => void) {
    return new WebProgressChannel<Message>(newChannelId(), onMessage)
  },

  dialogs: {
    open: async () => {
      throw unavailable('The system file picker')
    },
    save: async () => {
      throw unavailable('The system save dialog')
    },
  },

  paths: {
    inDownloads: async (fileName) => `downloads/${fileName}`,
  },

  files: {
    async upload(files, options) {
      // Large files go in pieces that continue after a lost connection (`webUpload.ts`).
      if (options?.resumable) return uploadAll(files, files.map(() => null), options.onProgress)
      // One file per request: `POST /files` answers `{paths: [path]}`.
      const paths: string[] = []
      for (const file of files) {
        const form = new FormData()
        form.append('file', file, file.name)
        const body = await send('/files', { method: 'POST', headers: { Accept: 'application/json' }, body: form })
        const uploaded = uploadedPaths(body)
        if (uploaded.length === 0) {
          throw { code: 'internal', message: `The Studio server answered the upload of ${file.name} with something unexpected` }
        }
        paths.push(...uploaded)
      }
      return paths
    },
    uploadFolder: (files, options) => uploadFolderFiles(files, options?.onProgress),
    async download(path) {
      const link = document.createElement('a')
      link.href = downloadUrl(path)
      link.download = lastSegment(path)
      link.rel = 'noopener'
      document.body.append(link)
      link.click()
      link.remove()
    },
  },

  // Drops arrive as HTML drag and drop in the page (`useFileDropZone`), not from the window.
  onWindowDragDrop: async () => () => {},

  app: {
    version: async () => __APP_VERSION__,
  },

  updater: {
    check: async () => null,
    relaunch: async () => {
      window.location.reload()
    },
  },
  push: webPush,
}
