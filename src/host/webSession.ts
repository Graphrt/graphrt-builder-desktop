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
  /** True when this Studio runs without the internet (air-gapped); the page then hides what needs it. */
  airgapped?: boolean
  /** Where "Sign in with Google" goes: the team server's sign-in, which comes back to the page. */
  loginUrl: string
}

/** The sign-in address when the server does not name one: the Studio server's own sign-in, which hands over to the team hub. */
export const defaultLoginUrl = '/auth/login?return_to=/'

let currentSession: StudioSession | null = null
/** The session check in flight, so requests made before the first answer share it. */
let pendingSessionCheck: Promise<StudioSession> | null = null
const signedOutListeners = new Set<() => void>()
const sessionChangedListeners = new Set<() => void>()

/** What a screen can show about the session: who, which role, signed in or not. */
function sessionIdentity(session: StudioSession | null): string {
  return session ? `${session.signedIn}|${session.user?.email ?? ''}|${session.role ?? ''}|${session.team ?? ''}|${session.airgapped ?? false}` : ''
}

function rememberSession(session: StudioSession): void {
  const changed = sessionIdentity(currentSession) !== sessionIdentity(session)
  currentSession = session
  if (changed) for (const listener of sessionChangedListeners) listener()
}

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
  const airgapped = body.airgapped === true ? true : undefined
  return { signedIn: body.signedIn, csrfToken, user, role, team, airgapped, loginUrl }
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
      const session = parseStudioSession(await response.json())
      rememberSession(session)
      return session
    } finally {
      pendingSessionCheck = null
    }
  })()
  return pendingSessionCheck
}

/**
 * Asks the server again who is signed in, even when the page already knows: after the sign-in
 * changed in another tab (the CSRF token of this page no longer fits) or when the server says
 * the person's role may have changed. Tells {@link onStudioSessionChanged} listeners when the
 * person, the role or the sign-in state is different now.
 *
 * @throws Error - when the server cannot be reached or answers with an error
 */
export async function refreshStudioSession(): Promise<StudioSession> {
  // A check already in flight started before this call; wait for it, then ask once more.
  if (pendingSessionCheck) await pendingSessionCheck.catch(() => undefined)
  return fetchStudioSession()
}

/**
 * Subscribes to the session changing (another person, another role, signed out). Screens that
 * show or hide things by role read {@link lastStudioSession} again when it fires.
 *
 * @returns An unsubscribe function
 */
export function onStudioSessionChanged(listener: () => void): () => void {
  sessionChangedListeners.add(listener)
  return () => sessionChangedListeners.delete(listener)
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
  rememberSession({ ...currentSession, signedIn: false, csrfToken: undefined, user: undefined })
  for (const listener of signedOutListeners) listener()
}

/**
 * Ends the sign-in at the server (`POST /auth/logout`): the server forgets the session, signs
 * out of the team server and clears the cookie. A page whose CSRF token is stale (the person
 * signed in again in another tab) asks for the current one and tries once more. A session that
 * is already gone counts as signed out.
 *
 * @throws Error - when the server cannot be reached or refuses
 */
export async function signOutOfStudio(): Promise<void> {
  const attempt = async (): Promise<Response> =>
    fetch('/auth/logout', { method: 'POST', credentials: 'same-origin', headers: { Accept: 'application/json', 'X-CSRF-Token': await csrfToken() } })
  let response = await attempt()
  if (response.status === 403) {
    const staleToken = currentSession?.csrfToken
    const session = await refreshStudioSession().catch(() => null)
    if (session?.signedIn && session.csrfToken && session.csrfToken !== staleToken) response = await attempt()
  }
  if (!response.ok && response.status !== 401) throw new Error(`The server could not sign you out (HTTP ${response.status})`)
  rememberSession({ signedIn: false, loginUrl: currentSession?.loginUrl ?? defaultLoginUrl })
}

/** Forgets the remembered session (tests). */
export function resetStudioSessionForTests(): void {
  currentSession = null
  pendingSessionCheck = null
  signedOutListeners.clear()
  sessionChangedListeners.clear()
}
