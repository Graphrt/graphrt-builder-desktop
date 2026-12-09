import { csrfToken, refreshStudioSession, lastStudioSession, reportStudioSignedOut } from './webSession'

/**
 * Uploads that continue: a large file goes to the Studio server in pieces (`POST /uploads`,
 * `PATCH /uploads/{id}?offset=`, `GET /uploads/{id}`). After a lost connection the page asks the
 * server where it stopped and sends the rest; after a closed tab the same file chosen again
 * continues from where the server stopped (the upload id is kept in the browser's storage).
 */

/** Where a file of several lands: `uploads/<batch>/<path>` on the server. */
export interface FolderPlace {
  batch: string
  path: string
}

/** Progress of a set of files, for a bar. */
export interface UploadProgress {
  fileName: string
  /** 1 based position of the file being sent. */
  fileNumber: number
  fileCount: number
  sentBytes: number
  totalBytes: number
}

export interface UploadDeps {
  fetchImpl: typeof fetch
  storage: Pick<Storage, 'getItem' | 'setItem' | 'removeItem'> | null
  sleep: (milliseconds: number) => Promise<void>
  /** Waits before each retry of a piece, in order; the upload stops after the last one. */
  retryDelays: readonly number[]
}

function defaultStorage(): UploadDeps['storage'] {
  try {
    return window.localStorage
  } catch {
    return null
  }
}

export function defaultUploadDeps(): UploadDeps {
  return {
    fetchImpl: (input, init) => fetch(input, init),
    storage: defaultStorage(),
    sleep: (milliseconds) => new Promise((resolve) => setTimeout(resolve, milliseconds)),
    retryDelays: [1_000, 2_000, 4_000, 8_000, 16_000, 30_000],
  }
}

interface ServerProgress {
  id: string
  offset: number
  size: number
  done: boolean
  path?: string
  chunkBytes: number
}

interface Answer {
  status: number
  body: unknown
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null
}

function parseProgress(body: unknown): ServerProgress | null {
  if (!isRecord(body)) return null
  const { id, offset, size, done, path, chunkBytes } = body
  if (typeof id !== 'string' || typeof offset !== 'number' || typeof size !== 'number' || typeof done !== 'boolean') return null
  return { id, offset, size, done, path: typeof path === 'string' ? path : undefined, chunkBytes: typeof chunkBytes === 'number' && chunkBytes > 0 ? chunkBytes : 4 * 1024 * 1024 }
}

/** What `toBackendError` reads. */
function backendError(answer: Answer): { code: string; message: string } {
  const body = answer.body
  if (isRecord(body) && typeof body.code === 'string' && typeof body.message === 'string') return { code: body.code, message: body.message }
  return { code: answer.status === 401 ? 'unauthenticated' : 'internal', message: `The Studio server answered the upload with HTTP ${answer.status}` }
}

/** Thrown when the connection broke and the retries ran out; choosing the file again continues. */
const connectionLost = { code: 'internal', message: 'The connection was lost during the upload. Choose the same file again to continue from where it stopped.' }

async function readBody(response: Response): Promise<unknown> {
  const text = await response.text()
  if (text.length === 0) return null
  try {
    return JSON.parse(text) as unknown
  } catch {
    return text
  }
}

function isStaleToken(answer: Answer): boolean {
  return answer.status === 403 && isRecord(answer.body) && answer.body.code === 'forbidden' && typeof answer.body.message === 'string' && answer.body.message.includes('did not come from this Studio page')
}

/** One request with the session's tokens; repeated once when the page's CSRF token is stale. */
async function request(deps: UploadDeps, url: string, init: RequestInit): Promise<Answer> {
  const once = async (): Promise<Answer> => {
    const response = await deps.fetchImpl(url, { ...init, credentials: 'same-origin', headers: { ...init.headers, 'X-CSRF-Token': await csrfToken() } })
    return { status: response.status, body: await readBody(response) }
  }
  let answer = await once()
  if (isStaleToken(answer)) {
    const stale = lastStudioSession()?.csrfToken
    const session = await refreshStudioSession().catch(() => null)
    if (session?.signedIn && session.csrfToken && session.csrfToken !== stale) answer = await once()
  }
  if (answer.status === 401) reportStudioSignedOut()
  return answer
}

const json = { 'Content-Type': 'application/json', Accept: 'application/json' }

/** 32 random hex characters: the name of a set of files on the server. */
export function newBatchId(): string {
  return Array.from(crypto.getRandomValues(new Uint8Array(16)), (byte) => byte.toString(16).padStart(2, '0')).join('')
}

function storageKey(file: File, place: FolderPlace | null): string {
  return `graphrt-studio-upload:${place ? `${place.batch}/${place.path}` : ''}:${file.name}:${file.size}:${file.lastModified}`
}

function remember(deps: UploadDeps, key: string, id: string | null): void {
  try {
    if (id === null) deps.storage?.removeItem(key)
    else deps.storage?.setItem(key, id)
  } catch {
    // Storage can be off (private window): the upload still works, it just cannot continue after a reload.
  }
}

function recall(deps: UploadDeps, key: string): string | null {
  try {
    return deps.storage?.getItem(key) ?? null
  } catch {
    return null
  }
}

/** Where the server stopped, or null when it has no such upload (swept or finished). */
async function askWhereItStopped(deps: UploadDeps, id: string): Promise<ServerProgress | null> {
  for (const delay of [0, ...deps.retryDelays]) {
    if (delay > 0) await deps.sleep(delay)
    let answer: Answer
    try {
      answer = await request(deps, `/uploads/${id}`, { method: 'GET', headers: { Accept: 'application/json' } })
    } catch {
      continue
    }
    if (answer.status === 404) return null
    const progress = answer.status === 200 ? parseProgress(answer.body) : null
    if (progress) return progress
    if (answer.status >= 400 && answer.status < 500) throw backendError(answer)
  }
  throw connectionLost
}

async function startOnServer(deps: UploadDeps, file: File, place: FolderPlace | null): Promise<ServerProgress> {
  const body = JSON.stringify({ name: file.name, size: file.size, ...(place ? { folder: place } : {}) })
  let answer: Answer
  try {
    answer = await request(deps, '/uploads', { method: 'POST', headers: json, body })
  } catch {
    throw connectionLost
  }
  const progress = answer.status === 200 ? parseProgress(answer.body) : null
  if (!progress) throw backendError(answer)
  return progress
}

/**
 * Sends one file in pieces and resolves to the path it has on the server.
 *
 * @param place - Where it goes among several files, or null for a file of its own
 * @param onSent - Called with the bytes the server has, after every piece
 * @throws `{code, message}` - the server's refusal (full space, too large) or a connection that did not come back
 */
export async function uploadInPieces(file: File, place: FolderPlace | null, onSent: (sentBytes: number) => void, deps: UploadDeps = defaultUploadDeps()): Promise<string> {
  const key = storageKey(file, place)
  const kept = recall(deps, key)
  let state = kept ? await askWhereItStopped(deps, kept) : null
  if (!state) state = await startOnServer(deps, file, place)
  remember(deps, key, state.done ? null : state.id)
  onSent(state.offset)
  while (!state.done) {
    const { id, offset, chunkBytes } = state
    const piece = file.slice(offset, offset + chunkBytes)
    let next: ServerProgress | null = null
    for (const delay of [0, ...deps.retryDelays]) {
      if (delay > 0) await deps.sleep(delay)
      let answer: Answer
      try {
        answer = await request(deps, `/uploads/${id}?offset=${offset}`, { method: 'PATCH', headers: { 'Content-Type': 'application/octet-stream', Accept: 'application/json' }, body: piece })
      } catch {
        continue
      }
      next = answer.status === 200 ? parseProgress(answer.body) : null
      if (next) break
      if (answer.status === 409) {
        // The server has another count than this page (a piece arrived but its answer was lost): go on from the server's.
        next = await askWhereItStopped(deps, id)
        if (next) break
      }
      if (answer.status >= 400 && answer.status < 500) {
        remember(deps, key, null)
        throw backendError(answer)
      }
    }
    if (!next) throw connectionLost
    state = next
    onSent(state.offset)
  }
  remember(deps, key, null)
  if (!state.path) throw { code: 'internal', message: `The Studio server finished the upload of ${file.name} without saying where it is` }
  return state.path
}

/** A file of a folder with its path inside the folder. */
export interface FolderFile {
  file: File
  /** `Handbook/hr/leave.pdf`: starts with the folder's name. */
  path: string
}

/**
 * Sends files and reports one progress over all of them.
 *
 * @param places - One per file: where it lands among several files, or null for a file of its own
 */
export async function uploadAll(
  files: readonly File[],
  places: ReadonlyArray<FolderPlace | null>,
  onProgress: ((progress: UploadProgress) => void) | undefined,
  deps: UploadDeps = defaultUploadDeps(),
): Promise<string[]> {
  const totalBytes = files.reduce((sum, file) => sum + file.size, 0)
  const paths: string[] = []
  let finishedBytes = 0
  for (const [index, file] of files.entries()) {
    const report = (sentBytes: number) => onProgress?.({ fileName: file.name, fileNumber: index + 1, fileCount: files.length, sentBytes: finishedBytes + sentBytes, totalBytes })
    report(0)
    paths.push(await uploadInPieces(file, places[index] ?? null, report, deps))
    finishedBytes += file.size
    report(0)
  }
  return paths
}

function batchKey(files: readonly FolderFile[]): string {
  const bytes = files.reduce((sum, { file }) => sum + file.size, 0)
  const first = files[0]?.path.split('/')[0] ?? ''
  return `graphrt-studio-batch:${first}:${files.length}:${bytes}`
}

/**
 * Sends the files of a folder (or of several files picked together) into one folder on the
 * server and resolves to that folder's path, to be a knowledge source of kind folder. The same
 * set chosen again after a lost connection or a closed tab goes into the same folder and
 * continues where each file stopped.
 */
export async function uploadFolderFiles(files: readonly FolderFile[], onProgress: ((progress: UploadProgress) => void) | undefined, deps: UploadDeps = defaultUploadDeps()): Promise<string> {
  const folderName = files[0]?.path.split('/')[0]
  if (!folderName) throw { code: 'invalid_input', message: 'There is no file to upload' }
  const key = batchKey(files)
  const batch = recall(deps, key) ?? newBatchId()
  remember(deps, key, batch)
  const places = files.map((entry) => ({ batch, path: entry.path }))
  await uploadAll(
    files.map((entry) => entry.file),
    places,
    onProgress,
    deps,
  )
  remember(deps, key, null)
  return `uploads/${batch}/${folderName}`
}
