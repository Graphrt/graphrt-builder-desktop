import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { downloadUrl, uploadedPaths, webHost } from '../web'
import { fetchStudioSession, onStudioSessionChanged, onStudioSignedOut, parseStudioSession, resetStudioSessionForTests } from '../webSession'

type Listener = (event: MessageEvent) => void

/** A stand-in for the browser's EventSource: tests push events into it by name. */
class FakeEventSource {
  static instances: FakeEventSource[] = []
  readonly url: string
  readonly withCredentials: boolean
  closed = false
  private readonly listeners = new Map<string, Set<Listener>>()

  constructor(url: string, init?: EventSourceInit) {
    this.url = url
    this.withCredentials = init?.withCredentials ?? false
    FakeEventSource.instances.push(this)
  }

  addEventListener(name: string, listener: Listener) {
    const forName = this.listeners.get(name) ?? new Set<Listener>()
    forName.add(listener)
    this.listeners.set(name, forName)
  }

  removeEventListener(name: string, listener: Listener) {
    this.listeners.get(name)?.delete(listener)
  }

  listenerCount(name: string): number {
    return this.listeners.get(name)?.size ?? 0
  }

  emit(name: string, data: string) {
    for (const listener of this.listeners.get(name) ?? []) listener(new MessageEvent(name, { data }))
  }

  close() {
    this.closed = true
  }
}

function jsonResponse(status: number, body: unknown): Response {
  return new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } })
}

const fetchMock = vi.fn<typeof fetch>()

beforeEach(async () => {
  FakeEventSource.instances = []
  vi.stubGlobal('EventSource', FakeEventSource)
  vi.stubGlobal('fetch', fetchMock)
  fetchMock.mockReset()
  resetStudioSessionForTests()
  // Signed in unless a test says otherwise; fetch calls start from 0 again.
  await signIn()
  fetchMock.mockClear()
})

afterEach(() => {
  vi.unstubAllGlobals()
  vi.useRealTimers()
})

async function signIn(csrfToken = 'csrf-1'): Promise<void> {
  fetchMock.mockResolvedValueOnce(jsonResponse(200, { signedIn: true, csrfToken, user: { name: 'Ayu', email: 'ayu@example.com' }, loginUrl: '/auth/login' }))
  await fetchStudioSession()
}

describe('parseStudioSession', () => {
  it('keeps the contract fields and falls back to the Studio sign-in', () => {
    expect(parseStudioSession({ signedIn: false })).toEqual({ signedIn: false, csrfToken: undefined, user: undefined, loginUrl: '/auth/login?return_to=/' })
    expect(parseStudioSession({ signedIn: true, csrfToken: 't', user: { email: 'a@b.c' }, loginUrl: '/x' })).toEqual({
      signedIn: true,
      csrfToken: 't',
      user: { name: 'a@b.c', email: 'a@b.c' },
      loginUrl: '/x',
    })
  })

  it('reads airgapped only when the server says true', () => {
    expect(parseStudioSession({ signedIn: true, airgapped: true }).airgapped).toBe(true)
    expect(parseStudioSession({ signedIn: true, airgapped: false }).airgapped).toBeUndefined()
    expect(parseStudioSession({ signedIn: true, airgapped: 'yes' }).airgapped).toBeUndefined()
    expect(parseStudioSession({ signedIn: true }).airgapped).toBeUndefined()
  })

  it('refuses an answer without signedIn', () => {
    expect(() => parseStudioSession({ user: {} })).toThrow('unexpected')
    expect(() => parseStudioSession(null)).toThrow('unexpected')
  })
})

describe('webHost.invoke', () => {
  it('posts the arguments to /rpc/{command} with the CSRF token and returns the result', async () => {
    await signIn('token-abc')
    fetchMock.mockResolvedValueOnce(jsonResponse(200, [{ id: 'a1' }]))
    await expect(webHost.invoke('list_agents', { includeArchived: false })).resolves.toEqual([{ id: 'a1' }])
    const [url, init] = fetchMock.mock.calls[1]
    expect(url).toBe('/rpc/list_agents')
    expect(init?.method).toBe('POST')
    expect(init?.credentials).toBe('same-origin')
    expect(init?.body).toBe('{"includeArchived":false}')
    expect((init?.headers as Record<string, string>)['X-CSRF-Token']).toBe('token-abc')
  })

  it('sends an empty object without arguments and resolves null for an empty answer', async () => {
    fetchMock.mockResolvedValueOnce(new Response('', { status: 200 }))
    await expect(webHost.invoke('stop_builder')).resolves.toBeNull()
    expect(fetchMock.mock.calls[0][1]?.body).toBe('{}')
  })

  it('rejects with the backend error the server sent', async () => {
    fetchMock.mockResolvedValueOnce(jsonResponse(404, { code: 'not_found', message: 'agent not found', details: null }))
    await expect(webHost.invoke('get_agent', { agentId: 'x' })).rejects.toEqual({ code: 'not_found', message: 'agent not found', details: null })
  })

  it('rejects with an internal error naming the status when the body is not a backend error', async () => {
    fetchMock.mockResolvedValueOnce(new Response('Bad gateway', { status: 502 }))
    await expect(webHost.invoke('list_agents')).rejects.toEqual({ code: 'internal', message: 'The Studio server answered HTTP 502: Bad gateway' })
  })

  it('rejects in plain words when the server cannot be reached', async () => {
    fetchMock.mockRejectedValueOnce(new TypeError('Failed to fetch'))
    await expect(webHost.invoke('list_agents')).rejects.toEqual({ code: 'internal', message: 'Could not reach the Studio server: Failed to fetch' })
  })

  it('reports the end of the session on 401', async () => {
    const signedOut = vi.fn()
    onStudioSignedOut(signedOut)
    fetchMock.mockResolvedValueOnce(jsonResponse(401, { code: 'unauthenticated', message: 'Sign in again' }))
    await expect(webHost.invoke('list_agents')).rejects.toMatchObject({ code: 'unauthenticated' })
    expect(signedOut).toHaveBeenCalledOnce()
  })

  it('takes the new CSRF token and repeats the request once when the sign-in changed in another tab', async () => {
    const changed = vi.fn()
    onStudioSessionChanged(changed)
    fetchMock.mockResolvedValueOnce(jsonResponse(403, { code: 'forbidden', message: 'the request did not come from this Studio page (reload it)', details: null }))
    fetchMock.mockResolvedValueOnce(jsonResponse(200, { signedIn: true, csrfToken: 'csrf-2', user: { name: 'Budi', email: 'budi@example.com' }, role: 'viewer', loginUrl: '/auth/login' }))
    fetchMock.mockResolvedValueOnce(jsonResponse(200, { id: 'a1', name: 'New name' }))
    await expect(webHost.invoke('get_agent', { agentId: 'a1' })).resolves.toEqual({ id: 'a1', name: 'New name' })
    expect(fetchMock.mock.calls.map(([url]) => url)).toEqual(['/rpc/get_agent', '/session', '/rpc/get_agent'])
    expect((fetchMock.mock.calls[0][1]?.headers as Record<string, string>)['X-CSRF-Token']).toBe('csrf-1')
    expect((fetchMock.mock.calls[2][1]?.headers as Record<string, string>)['X-CSRF-Token']).toBe('csrf-2')
    expect(changed).toHaveBeenCalledOnce()
  })

  it('does not loop when the 403 stays after the session was asked again', async () => {
    const forbidden = { code: 'forbidden', message: 'the request did not come from this Studio page (reload it)', details: null }
    fetchMock.mockResolvedValueOnce(jsonResponse(403, forbidden))
    fetchMock.mockResolvedValueOnce(jsonResponse(200, { signedIn: true, csrfToken: 'csrf-1', user: { name: 'Ayu', email: 'ayu@example.com' }, loginUrl: '/auth/login' }))
    await expect(webHost.invoke('get_agent', { agentId: 'a1' })).rejects.toEqual(forbidden)
    expect(fetchMock).toHaveBeenCalledTimes(2)
  })

  it('does not ask for the session on other 403 answers', async () => {
    fetchMock.mockResolvedValueOnce(jsonResponse(403, { code: 'forbidden', message: 'you may only look at this agent', details: null }))
    await expect(webHost.invoke('delete_agent', { agentId: 'a1' })).rejects.toMatchObject({ code: 'forbidden' })
    expect(fetchMock).toHaveBeenCalledTimes(1)
  })

  it('waits for the session check before the first request, to send its CSRF token', async () => {
    resetStudioSessionForTests()
    fetchMock.mockResolvedValueOnce(jsonResponse(200, { signedIn: true, csrfToken: 'first-token', loginUrl: '/auth/login' }))
    fetchMock.mockResolvedValueOnce(jsonResponse(200, { theme: 'dark' }))
    await expect(webHost.invoke('get_app_settings')).resolves.toEqual({ theme: 'dark' })
    expect(fetchMock.mock.calls.map(([url]) => url)).toEqual(['/session', '/rpc/get_app_settings'])
    expect((fetchMock.mock.calls[1][1]?.headers as Record<string, string>)['X-CSRF-Token']).toBe('first-token')
  })

  it('does not report a session end while nobody was signed in', async () => {
    resetStudioSessionForTests()
    const signedOut = vi.fn()
    onStudioSignedOut(signedOut)
    fetchMock.mockResolvedValueOnce(jsonResponse(200, { signedIn: false, loginUrl: '/auth/login' }))
    fetchMock.mockResolvedValueOnce(jsonResponse(401, { code: 'unauthenticated', message: 'Sign in' }))
    await expect(webHost.invoke('get_app_settings')).rejects.toMatchObject({ code: 'unauthenticated' })
    expect(signedOut).not.toHaveBeenCalled()
  })

  it('escapes the command name in the path', async () => {
    fetchMock.mockResolvedValueOnce(jsonResponse(200, null))
    await webHost.invoke('../session')
    expect(fetchMock.mock.calls[0][0]).toBe('/rpc/..%2Fsession')
  })
})

describe('webHost.listen', () => {
  it('shares one /events stream, parses payloads and closes it after the last unsubscribe', async () => {
    const agentChanges: unknown[] = []
    const runChanges: unknown[] = []
    const stopAgents = await webHost.listen('agents-changed', (payload) => agentChanges.push(payload))
    const stopRuns = await webHost.listen('run-event', (payload) => runChanges.push(payload))
    expect(FakeEventSource.instances).toHaveLength(1)
    const [stream] = FakeEventSource.instances
    expect(stream.url).toBe('/events')
    expect(stream.withCredentials).toBe(true)

    stream.emit('agents-changed', '{"agentId":"a1"}')
    stream.emit('run-event', '"started"')
    expect(agentChanges).toEqual([{ agentId: 'a1' }])
    expect(runChanges).toEqual(['started'])

    stopAgents()
    stopAgents()
    expect(stream.closed).toBe(false)
    expect(stream.listenerCount('agents-changed')).toBe(0)
    stopRuns()
    expect(stream.closed).toBe(true)

    await webHost.listen('agents-changed', () => {})
    expect(FakeEventSource.instances).toHaveLength(2)
  })
})

describe('webHost progress channels', () => {
  it('opens /channels/{id}, travels as {__channel} in the arguments and closes on end', async () => {
    const progress: unknown[] = []
    const channel = await webHost.createProgressChannel((message) => progress.push(message))
    const stream = FakeEventSource.instances.at(-1)
    expect(stream?.url).toBe(`/channels/${channel.id}`)
    expect(JSON.parse(JSON.stringify({ onProgress: channel }))).toEqual({ onProgress: { __channel: String(channel.id) } })

    fetchMock.mockImplementationOnce(async () => {
      stream?.emit('message', '{"step":"draft"}')
      stream?.emit('end', '')
      return jsonResponse(200, { agentId: 'a1' })
    })
    await expect(webHost.invoke('build_agent', { description: 'x', onProgress: channel })).resolves.toEqual({ agentId: 'a1' })
    expect(progress).toEqual([{ step: 'draft' }])
    expect(stream?.closed).toBe(true)
  })

  it('closes a channel whose end never came, shortly after the command', async () => {
    vi.useFakeTimers()
    const channel = await webHost.createProgressChannel(() => {})
    const stream = FakeEventSource.instances.at(-1)
    fetchMock.mockResolvedValueOnce(jsonResponse(200, null))
    const done = webHost.invoke('build_agent', { onProgress: channel })
    await vi.advanceTimersByTimeAsync(2_000)
    await done
    expect(stream?.closed).toBe(true)
  })

  it('makes a different id each time', async () => {
    const first = await webHost.createProgressChannel(() => {})
    const second = await webHost.createProgressChannel(() => {})
    expect(first.id).not.toBe(second.id)
    expect(Number.isSafeInteger(first.id)).toBe(true)
  })
})

describe('webHost.files', () => {
  it('uploads each file as multipart and returns the server paths in order', async () => {
    await signIn('csrf-up')
    fetchMock.mockResolvedValueOnce(jsonResponse(200, { paths: ['uploads/1/a.pdf'] })).mockResolvedValueOnce(jsonResponse(200, { paths: ['uploads/1/b.csv'] }))
    const paths = await webHost.files.upload([new File(['a'], 'a.pdf'), new File(['b'], 'b.csv')])
    expect(paths).toEqual(['uploads/1/a.pdf', 'uploads/1/b.csv'])
    const uploads = fetchMock.mock.calls.slice(1)
    expect(uploads.map(([url]) => url)).toEqual(['/files', '/files'])
    expect(uploads.map(([, init]) => ((init?.body as FormData).get('file') as File).name)).toEqual(['a.pdf', 'b.csv'])
    expect((uploads[0][1]?.headers as Record<string, string>)['X-CSRF-Token']).toBe('csrf-up')
  })

  it('refuses an upload answer without paths', async () => {
    fetchMock.mockResolvedValueOnce(jsonResponse(200, { paths: [] }))
    await expect(webHost.files.upload([new File(['a'], 'a.pdf')])).rejects.toMatchObject({ code: 'internal' })
  })

  it('reads {paths} as the contract has it and a single {path} as a fallback', () => {
    expect(uploadedPaths({ paths: ['uploads/1/a.pdf'] })).toEqual(['uploads/1/a.pdf'])
    expect(uploadedPaths({ path: 'uploads/1/a.pdf' })).toEqual(['uploads/1/a.pdf'])
    expect(uploadedPaths({ paths: ['ok', 3] })).toEqual([])
    expect(uploadedPaths({ paths: [''] })).toEqual([])
    expect(uploadedPaths('nope')).toEqual([])
  })

  it('uploads nothing for no files', async () => {
    await expect(webHost.files.upload([])).resolves.toEqual([])
    expect(fetchMock).not.toHaveBeenCalled()
  })

  it('downloads through a link to GET /files?path=', async () => {
    const clicked: Array<{ href: string; download: string }> = []
    const click = vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(function (this: HTMLAnchorElement) {
      clicked.push({ href: this.getAttribute('href') ?? '', download: this.download })
    })
    await webHost.files.download('downloads/report 1.pdf')
    expect(clicked).toEqual([{ href: '/files?path=downloads%2Freport%201.pdf', download: 'report 1.pdf' }])
    expect(document.querySelector('a[download]')).toBeNull()
    click.mockRestore()
  })

  it('puts downloads in the session download folder', async () => {
    await expect(webHost.paths.inDownloads('agents.json')).resolves.toBe('downloads/agents.json')
    expect(downloadUrl('a&b')).toBe('/files?path=a%26b')
  })
})

describe('webHost without a computer', () => {
  it('has no system dialogs, no updater and no window drops', async () => {
    await expect(webHost.dialogs.open({ title: 'Pick', multiple: false })).rejects.toThrow('not available in Graphrt Studio')
    await expect(webHost.dialogs.save({ title: 'Save', defaultPath: 'x' })).rejects.toThrow('not available in Graphrt Studio')
    await expect(webHost.updater.check()).resolves.toBeNull()
    const stop = await webHost.onWindowDragDrop(() => {})
    expect(stop()).toBeUndefined()
  })
})
