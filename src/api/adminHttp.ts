import { csrfToken, reportStudioSignedOut } from '@/host/webSession'

/** The error of an `/api/admin/*` call: the HTTP status says "not an owner" (403), "not set up" (404), "last owner" (409). */
export class AdminRequestError extends Error {
  constructor(
    message: string,
    readonly status: number,
  ) {
    super(message)
    this.name = 'AdminRequestError'
  }
}

/** The server's own words for a refusal (`{message}`), when it sent some. */
function readMessage(text: string): string | null {
  try {
    const body: unknown = JSON.parse(text)
    if (typeof body === 'object' && body !== null && 'message' in body && typeof body.message === 'string') return body.message
  } catch {
    // Not JSON: the status alone is told.
  }
  return null
}

/**
 * Calls an endpoint of the Studio server's admin API (same origin, session cookie, CSRF token).
 *
 * @returns The JSON answer, or null for an empty one
 * @throws AdminRequestError - with the HTTP status when the server refuses; status 0 when it cannot be reached
 */
export async function adminRequest(method: 'GET' | 'POST' | 'PUT' | 'DELETE', path: string, body?: unknown): Promise<unknown> {
  let response: Response
  try {
    response = await fetch(path, {
      method,
      credentials: 'same-origin',
      headers: { Accept: 'application/json', 'X-CSRF-Token': await csrfToken(), ...(body === undefined ? {} : { 'Content-Type': 'application/json' }) },
      ...(body === undefined ? {} : { body: JSON.stringify(body) }),
    })
  } catch (networkError) {
    throw new AdminRequestError(`Could not reach the Studio server: ${networkError instanceof Error ? networkError.message : String(networkError)}`, 0)
  }
  if (response.status === 401) reportStudioSignedOut()
  const text = await response.text()
  if (!response.ok) throw new AdminRequestError(readMessage(text) ?? `The Studio server answered HTTP ${response.status}`, response.status)
  return text.length === 0 ? null : (JSON.parse(text) as unknown)
}
