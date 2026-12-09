import { adminRequest } from './adminHttp'

/**
 * What changed in the team's Studio itself (owners only): model keys, secrets and publishing.
 * The team server's activity log does not see these, so the Studio server keeps its own short
 * log and answers `GET /api/admin/changes`. Names only: a value never comes through here.
 */

export type ChangeOutcome = 'ok' | 'denied' | 'failed'

export interface StudioChange {
  atMs: number
  /** The name the person had when they acted. */
  actor: string
  /** `key.set`, `key.delete`, `key.connect`, `model.default`, `model.ollama_url`, `secret.set`, `secret.delete`, `agent.publish`, `agent.rotate_key`. */
  action: string
  /** The provider, the secret's name or the agent's id; empty when the action has none. */
  target: string
  outcome: ChangeOutcome
}

/** How many changes the card asks for. */
export const changesShown = 50

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
}

function readOutcome(value: unknown): ChangeOutcome {
  return value === 'denied' || value === 'failed' ? value : 'ok'
}

/**
 * Reads an answer of `GET /api/admin/changes`. Entries without an action or a time are dropped.
 *
 * @throws Error - when the answer is not an object with a `changes` list
 */
export function parseStudioChanges(body: unknown): StudioChange[] {
  if (!isRecord(body) || !Array.isArray(body.changes)) throw new Error('The Studio server answered the list of changes with something unexpected')
  return body.changes.flatMap((raw): StudioChange[] => {
    if (!isRecord(raw) || typeof raw.action !== 'string' || raw.action === '' || typeof raw.at_ms !== 'number') return []
    return [
      {
        atMs: raw.at_ms,
        actor: typeof raw.actor_name === 'string' ? raw.actor_name : '',
        action: raw.action,
        target: typeof raw.target === 'string' ? raw.target : '',
        outcome: readOutcome(raw.outcome),
      },
    ]
  })
}

/**
 * The newest changes, newest first.
 *
 * @throws AdminRequestError - with the HTTP status when the server refuses (403 not an owner, 404 an older Studio)
 */
export async function fetchStudioChanges(): Promise<StudioChange[]> {
  return parseStudioChanges(await adminRequest('GET', `/api/admin/changes?limit=${changesShown}`))
}
