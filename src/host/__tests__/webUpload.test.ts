import { beforeEach, describe, expect, it, vi } from 'vitest'
import { uploadAll, uploadFolderFiles, uploadInPieces, type UploadDeps } from '../webUpload'
import { resetStudioSessionForTests } from '../webSession'

/** A stand-in for the server's resumable upload routes, with a connection that can be cut. */
class FakeServer {
  uploads = new Map<string, { size: number; bytes: number[]; target: string }>()
  finished = new Map<string, string>()
  requests: string[] = []
  /** Pieces that arrive but whose answer is lost (the page sees a network error). */
  loseAnswerOf = 0
  /** Requests that fail before arriving. */
  dropNext = 0
  refuseWith: { status: number; code: string; message: string } | null = null
  private nextId = 1

  readonly fetchImpl = async (input: RequestInfo | URL, init?: RequestInit): Promise<Response> => {
    const url = String(input)
    if (url === '/session') return reply(200, { signedIn: true, csrfToken: 'token', loginUrl: '/login' })
    this.requests.push(`${init?.method ?? 'GET'} ${url}`)
    if (this.dropNext > 0) {
      this.dropNext -= 1
      throw new TypeError('network down')
    }
    if (url === '/uploads' && init?.method === 'POST') {
      if (this.refuseWith) return reply(this.refuseWith.status, { code: this.refuseWith.code, message: this.refuseWith.message })
      const request = JSON.parse(String(init.body)) as { name: string; size: number; folder?: { batch: string; path: string } }
      const id = `u${this.nextId++}`.padEnd(32, '0')
      const target = request.folder ? `/data/studio-files/acc/uploads/${request.folder.batch}/${request.folder.path}` : `/data/studio-files/acc/uploads/new/${request.name}`
      this.uploads.set(id, { size: request.size, bytes: [], target })
      return reply(200, progress(id, this.uploads.get(id), false))
    }
    const matched = /^\/uploads\/(\w+)(?:\?offset=(\d+))?$/.exec(url)
    if (!matched) return reply(404, { code: 'not_found', message: 'no such route' })
    const [, id, offset] = matched
    const upload = this.uploads.get(id)
    if (!upload) return reply(404, { code: 'not_found', message: 'this upload is gone' })
    if (init?.method === 'GET') return reply(200, progress(id, upload, false))
    if (Number(offset) !== upload.bytes.length) return reply(409, { code: 'offset_mismatch', message: `the server has ${upload.bytes.length} bytes` })
    const piece = new Uint8Array(await (init?.body as Blob).arrayBuffer())
    upload.bytes.push(...piece)
    const done = upload.bytes.length === upload.size
    if (done) {
      this.finished.set(id, upload.target)
      this.uploads.delete(id)
    }
    if (this.loseAnswerOf > 0) {
      this.loseAnswerOf -= 1
      throw new TypeError('answer lost')
    }
    return reply(200, { id, offset: upload.bytes.length, size: upload.size, done, path: done ? upload.target : undefined, chunkBytes: 4 })
  }
}

function progress(id: string, upload: { size: number; bytes: number[] } | undefined, done: boolean) {
  return { id, offset: upload?.bytes.length ?? 0, size: upload?.size ?? 0, done, chunkBytes: 4 }
}

function reply(status: number, body: unknown): Response {
  return new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } })
}

function memoryStorage(): UploadDeps['storage'] {
  const map = new Map<string, string>()
  return { getItem: (key) => map.get(key) ?? null, setItem: (key, value) => void map.set(key, value), removeItem: (key) => void map.delete(key) }
}

function depsFor(server: FakeServer, storage = memoryStorage()): UploadDeps {
  return { fetchImpl: server.fetchImpl as typeof fetch, storage, sleep: async () => {}, retryDelays: [1, 1, 1] }
}

const textFile = (name: string, text: string) => new File([text], name, { type: 'text/plain', lastModified: 1 })

beforeEach(() => resetStudioSessionForTests())

describe('uploads in pieces', () => {
  it('sends a file in several pieces and answers with its path', async () => {
    const server = new FakeServer()
    const sent: number[] = []
    const path = await uploadInPieces(textFile('handbook.txt', '0123456789'), null, (bytes) => sent.push(bytes), depsFor(server))
    expect(path).toBe('/data/studio-files/acc/uploads/new/handbook.txt')
    expect(server.requests.filter((request) => request.startsWith('PATCH'))).toEqual(['PATCH /uploads/u1000000000000000000000000000000?offset=0', 'PATCH /uploads/u1000000000000000000000000000000?offset=4', 'PATCH /uploads/u1000000000000000000000000000000?offset=8'])
    expect(sent).toEqual([0, 4, 8, 10])
  })

  it('retries a piece after a lost connection and goes on from where the server stopped', async () => {
    const server = new FakeServer()
    server.dropNext = 0
    const deps = depsFor(server)
    // The first piece arrives but its answer is lost: the retry gets a 409, asks, and continues at 4.
    server.loseAnswerOf = 1
    const path = await uploadInPieces(textFile('a.txt', '0123456789'), null, () => {}, deps)
    expect(path).toContain('a.txt')
    expect([...server.finished.keys()]).toHaveLength(1)
    expect(server.requests.some((request) => request.startsWith('GET /uploads/'))).toBe(true)
  })

  it('continues the same file chosen again after the page was closed', async () => {
    const server = new FakeServer()
    const storage = memoryStorage()
    server.dropNext = 0
    const file = textFile('big.txt', '0123456789')
    // Everything after the first piece fails until the retries run out.
    const failing = depsFor(server, storage)
    let calls = 0
    const flaky: UploadDeps = {
      ...failing,
      fetchImpl: (async (input: RequestInfo | URL, init?: RequestInit) => {
        if (String(input).includes('offset=4')) throw new TypeError('offline')
        calls += 1
        return server.fetchImpl(input, init)
      }) as typeof fetch,
    }
    await expect(uploadInPieces(file, null, () => {}, flaky)).rejects.toMatchObject({ message: expect.stringContaining('Choose the same file again') })
    expect(calls).toBeGreaterThan(0)
    const startedBefore = server.requests.filter((request) => request === 'POST /uploads').length
    // Back online, the same file: no new upload starts, the rest is sent.
    const path = await uploadInPieces(file, null, () => {}, depsFor(server, storage))
    expect(path).toContain('big.txt')
    expect(server.requests.filter((request) => request === 'POST /uploads')).toHaveLength(startedBefore)
    expect(server.finished.size).toBe(1)
  })

  it('starts over when the server forgot the upload', async () => {
    const server = new FakeServer()
    const storage = memoryStorage()
    const file = textFile('a.txt', '0123')
    storage?.setItem('graphrt-studio-upload::a.txt:4:1', 'gone'.padEnd(32, '0'))
    const path = await uploadInPieces(file, null, () => {}, depsFor(server, storage))
    expect(path).toContain('a.txt')
  })

  it('says what the server refused with and does not keep the upload', async () => {
    const server = new FakeServer()
    server.refuseWith = { status: 507, code: 'knowledge_space_full', message: "The team's knowledge space is full" }
    await expect(uploadInPieces(textFile('a.txt', '01'), null, () => {}, depsFor(server))).rejects.toEqual({ code: 'knowledge_space_full', message: "The team's knowledge space is full" })
  })

  it('reports one progress over many files and puts a folder in one place on the server', async () => {
    const server = new FakeServer()
    const events: string[] = []
    const folder = await uploadFolderFiles(
      [
        { file: textFile('a.md', 'aaaaaa'), path: 'Handbook/a.md' },
        { file: textFile('b.md', 'bbbb'), path: 'Handbook/hr/b.md' },
      ],
      (progress) => events.push(`${progress.fileNumber}/${progress.fileCount} ${progress.sentBytes}/${progress.totalBytes}`),
      depsFor(server),
    )
    expect(folder).toMatch(/^uploads\/[0-9a-f]{32}\/Handbook$/)
    const targets = [...server.finished.values()]
    expect(targets).toHaveLength(2)
    expect(targets.every((target) => target.includes(folder.split('/')[1]))).toBe(true)
    expect(targets.some((target) => target.endsWith('/Handbook/hr/b.md'))).toBe(true)
    expect(events[0]).toBe('1/2 0/10')
    expect(events.at(-1)).toBe('2/2 10/10')
    await expect(uploadFolderFiles([], undefined, depsFor(server))).rejects.toMatchObject({ code: 'invalid_input' })
  })

  it('uploadAll keeps the order of the files', async () => {
    const server = new FakeServer()
    const paths = await uploadAll([textFile('one.txt', 'x'), textFile('two.txt', 'y')], [null, null], undefined, depsFor(server))
    expect(paths.map((path) => path.split('/').pop())).toEqual(['one.txt', 'two.txt'])
    vi.useRealTimers()
  })
})
