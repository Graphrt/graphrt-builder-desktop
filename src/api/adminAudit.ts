import { adminRequest } from './adminHttp'

/**
 * The activity log of the team in Graphrt Studio (owners only). The Studio server answers
 * `GET /api/admin/audit` (a page of entries) and `GET /api/admin/audit/export` (the same
 * filters as a file). This is the one place that knows the shape of those answers.
 */

/** `ok`, `denied` or `failed`, as the audit log of the team server records it. */
export type AuditOutcome = 'ok' | 'denied' | 'failed'

export const auditOutcomes: readonly AuditOutcome[] = ['ok', 'denied', 'failed']

/** What the log can be narrowed by. Every field that is set narrows it. */
export interface AuditQuery {
  /** Entries at or after this instant. */
  since?: Date
  /** Entries before this instant. */
  until?: Date
  /** The person's id or email, exactly. */
  actor?: string
  /** An action, or a group with a trailing dot (`secret.`). */
  action?: string
  target?: string
  outcome?: AuditOutcome
  limit?: number
  /** The `nextCursor` of the previous page. */
  cursor?: string
}

export interface AuditEntry {
  /** Position in the log; unique and growing. */
  seq: number
  /** When it happened, milliseconds since 1970. */
  atMs: number
  /** Name or email of the person; empty when the system did it. */
  actor: string
  actorRole: string | null
  /** E.g. `member.role`, `secret.set`. */
  action: string
  target: string | null
  outcome: AuditOutcome
}

export interface AuditPage {
  entries: AuditEntry[]
  /** Pass as `cursor` for the next, older page; null on the last page. */
  nextCursor: string | null
}

/** Entries per page unless the caller asks for another number. */
export const defaultAuditPageSize = 50

const auditPath = '/api/admin/audit'
const exportPath = '/api/admin/audit/export'

/**
 * Turns the filters into the query string of both endpoints; empty filters are left out.
 *
 * @example
 * auditQueryString({ actor: 'ana@acme.test', outcome: 'failed', limit: 50 }) // "actor=ana%40acme.test&outcome=failed&limit=50"
 */
export function auditQueryString(query: AuditQuery): string {
  const parameters = new URLSearchParams()
  if (query.since) parameters.set('since', query.since.toISOString())
  if (query.until) parameters.set('until', query.until.toISOString())
  for (const key of ['actor', 'action', 'target', 'outcome', 'cursor'] as const) {
    const value = query[key]
    if (value) parameters.set(key, value)
  }
  if (query.limit !== undefined) parameters.set('limit', String(query.limit))
  return parameters.toString()
}

/** The address that downloads the entries matching `query` (the browser sends the session cookie). */
export function auditExportUrl(query: AuditQuery): string {
  const { cursor: _cursor, limit: _limit, ...filters } = query
  const queryString = auditQueryString(filters)
  return queryString ? `${exportPath}?${queryString}` : exportPath
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null
}

function readString(value: unknown): string | null {
  return typeof value === 'string' && value.length > 0 ? value : null
}

function readOutcome(value: unknown): AuditOutcome {
  return value === 'denied' || value === 'failed' ? value : 'ok'
}

/** Name or email of whoever did it: the actor's email, else its id, else nothing (the system). */
function readActor(actor: unknown): { name: string; role: string | null } {
  if (typeof actor === 'string') return { name: actor, role: null }
  if (!isRecord(actor)) return { name: '', role: null }
  return { name: readString(actor.name) ?? readString(actor.email) ?? readString(actor.id) ?? '', role: readString(actor.role) }
}

function readEntry(raw: unknown): AuditEntry | null {
  if (!isRecord(raw)) return null
  // The team server nests what happened in `event`; a flat entry is read the same way.
  const event = isRecord(raw.event) ? raw.event : raw
  const action = readString(event.action)
  const seq = typeof raw.seq === 'number' ? raw.seq : null
  const atMs = typeof raw.at_ms === 'number' ? raw.at_ms : typeof raw.atMs === 'number' ? raw.atMs : null
  if (!action || seq === null || atMs === null) return null
  const actor = readActor(event.actor)
  return { seq, atMs, actor: actor.name, actorRole: actor.role, action, target: readString(event.target), outcome: readOutcome(event.outcome) }
}

/**
 * Reads an answer of `GET /api/admin/audit`, keeping only the fields the page uses. Entries
 * that do not have an action, a position and a time are dropped.
 *
 * @throws Error - when the answer is not an object with an `entries` list
 */
export function parseAuditPage(body: unknown): AuditPage {
  if (!isRecord(body) || !Array.isArray(body.entries)) throw new Error('The Studio server answered the activity log with something unexpected')
  const nextCursor = readString(body.nextCursor) ?? readString(body.next_cursor) ?? (typeof body.next_before_seq === 'number' ? String(body.next_before_seq) : null)
  return { entries: body.entries.flatMap((raw) => readEntry(raw) ?? []), nextCursor }
}

/**
 * One page of the log, newest first.
 *
 * @throws AdminRequestError - with the HTTP status when the server refuses (403 not an owner, 404 not set up)
 */
export async function fetchAuditPage(query: AuditQuery): Promise<AuditPage> {
  return parseAuditPage(await adminRequest('GET', `${auditPath}?${auditQueryString({ limit: defaultAuditPageSize, ...query })}`))
}
