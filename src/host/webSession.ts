/**
 * The Studio sign-in as the builder server reports it (`GET /session`). The session itself is
 * an httpOnly cookie the page never reads; what the page keeps is the CSRF token every
 * changing request sends back in `X-CSRF-Token`.
 */

/** Who is signed in, when someone is. */
export interface StudioUser {
  name: string
  email: string
}

/** The answer of `GET /session`. */
export interface StudioSession {
  signedIn: boolean
  /** Sent back in `X-CSRF-Token` on every RPC and upload; present when signed in. */
  csrfToken?: string
  user?: StudioUser
  /** The person's role in the team (`viewer`, `operator`, `owner`), when the server says. */
  role?: 'viewer' | 'operator' | 'owner'
  /** The team of this Studio. */
  team?: string
  /** Where "Sign in with Google" goes: the team server's sign-in, which comes back to the page. */
  loginUrl: string
}

/** The sign-in address when the server does not name one: the Studio server's own sign-in, which hands over to the team hub. */
export const defaultLoginUrl = '/auth/login?return_to=/'

let currentSession: StudioSession | null = null
/** The session check in flight, so requests made before the first answer share it. */
let pendingSessionCheck: Promise<StudioSession> | null = null
const signedOutListeners = new Set<() => void>()

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null
}

/**
 * Reads an answer of `GET /session`, keeping only the fields of the contract.
 *
 * @example
 * parseStudioSession({ signedIn: false, loginUrl: '/auth/login?return_to=/' }).signedIn // false
 */
export function parseStudioSession(body: unknown): StudioSession {
  if (!isRecord(body) || typeof body.signedIn !== 'boolean') throw new Error('The server answered the session check with something unexpected')
  const loginUrl = typeof body.loginUrl === 'string' && body.loginUrl.length > 0 ? body.loginUrl : defaultLoginUrl
  const csrfToken = typeof body.csrfToken === 'string' ? body.csrfToken : undefined
  const rawUser = body.user
  const user = isRecord(rawUser) && typeof rawUser.email === 'string' ? { email: rawUser.email, name: typeof rawUser.name === 'string' ? rawUser.name : rawUser.email } : undefined
  const role = body.role === 'viewer' || body.role === 'operator' || body.role === 'owner' ? body.role : undefined
  const team = typeof body.team === 'string' && body.team.length > 0 ? body.team : undefined
  return { signedIn: body.signedIn, csrfToken, user, role, team, loginUrl }
}

/**
 * Asks the server who is signed in and remembers the answer (its CSRF token is what
 * {@link csrfToken} gives).
 *
 * @throws Error - when the server cannot be reached or answers with an error
 */
export function fetchStudioSession(): Promise<StudioSession> {
  pendingSessionCheck ??= (async () => {
    try {
      const response = await fetch('/session', { credentials: 'same-origin', headers: { Accept: 'application/json' } })
      if (!response.ok) throw new Error(`The server could not check the sign-in (HTTP ${response.status})`)
      currentSession = parseStudioSession(await response.json())
      return currentSession
    } finally {
      pendingSessionCheck = null
    }
  })()
  return pendingSessionCheck
}

/**
 * The CSRF token for the next request. A request made before the page knows the session (the
 * appearance is read before the first screen) waits for the session check first.
 */
export async function csrfToken(): Promise<string> {
  const session = currentSession ?? (await fetchStudioSession().catch(() => null))
  return session?.csrfToken ?? ''
}

/** The last session check, null before the first one. */
export function lastStudioSession(): StudioSession | null {
  return currentSession
}

/**
 * Subscribes to the session ending (the server answered 401): the page shows the sign-in again.
 *
 * @returns An unsubscribe function
 */
export function onStudioSignedOut(listener: () => void): () => void {
  signedOutListeners.add(listener)
  return () => signedOutListeners.delete(listener)
}

/**
 * Called by the web host when the server answers 401. Only a session that was signed in can
 * end; a request made while nobody is signed in changes nothing (the sign-in page is up).
 */
export function reportStudioSignedOut(): void {
  if (!currentSession?.signedIn) return
  currentSession = { ...currentSession, signedIn: false, csrfToken: undefined, user: undefined }
  for (const listener of signedOutListeners) listener()
}

/** Forgets the remembered session (tests). */
export function resetStudioSessionForTests(): void {
  currentSession = null
  pendingSessionCheck = null
  signedOutListeners.clear()
}
