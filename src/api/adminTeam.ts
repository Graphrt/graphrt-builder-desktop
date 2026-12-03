import { adminRequest } from './adminHttp'
import type { CollabMember, CollabRole, TeamInvite, TeamSecret } from './collabTypes'

/**
 * The team of this Studio for its owners: members, invites and secrets. The Studio server
 * answers `/api/admin/members`, `/invites` and `/secrets` for owners only, calling the team
 * server as the signed-in person. This is the one place that knows the shape of those answers.
 */

/** Who is in the team and who is asking. */
export interface TeamMembers {
  workspaceName: string
  /** The signed-in person's account id; null when the server does not say. */
  meId: string | null
  members: CollabMember[]
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null
}

function readText(value: unknown): string {
  return typeof value === 'string' ? value : ''
}

function readCount(value: unknown): number {
  return typeof value === 'number' && Number.isFinite(value) ? value : 0
}

function readRole(value: unknown): CollabRole {
  return value === 'owner' || value === 'operator' ? value : 'viewer'
}

function readList(body: unknown, key: string): unknown[] {
  const list = isRecord(body) ? body[key] : undefined
  return Array.isArray(list) ? list : []
}

/** Reads `GET /api/admin/members`. People without an id are dropped. */
export function parseTeamMembers(body: unknown): TeamMembers {
  const record = isRecord(body) ? body : {}
  const me = isRecord(record.me) ? readText(record.me.id) : ''
  const members = readList(body, 'members').flatMap((entry): CollabMember[] => {
    if (!isRecord(entry) || readText(entry.id).length === 0) return []
    const email = readText(entry.email)
    return [{ id: readText(entry.id), name: readText(entry.name) || email || readText(entry.id), email: email || null, color: readText(entry.color) || '#2DD4BF', role: readRole(entry.role) }]
  })
  return { workspaceName: readText(record.workspaceName), meId: me || null, members }
}

/** Reads `GET /api/admin/invites`. Invites without an id are dropped. */
export function parseTeamInvites(body: unknown): TeamInvite[] {
  return readList(body, 'invites').flatMap((entry): TeamInvite[] => {
    if (!isRecord(entry) || readText(entry.id).length === 0) return []
    return [
      {
        id: readText(entry.id),
        role: readRole(entry.role),
        email: readText(entry.email) || null,
        maxUses: readCount(entry.max_uses),
        uses: readCount(entry.uses),
        expiresMs: readCount(entry.expires_ms),
        createdMs: readCount(entry.created_ms),
        createdBy: readText(entry.created_by),
      },
    ]
  })
}

/** Reads `GET /api/admin/secrets`: names, who and when, never a value. Entries without a name are dropped. */
export function parseTeamSecrets(body: unknown): TeamSecret[] {
  return readList(body, 'secrets').flatMap((entry): TeamSecret[] => {
    if (!isRecord(entry) || readText(entry.name).length === 0) return []
    return [{ name: readText(entry.name), updatedMs: readCount(entry.updated_ms), updatedBy: readText(entry.updated_by) }]
  })
}

export async function listTeamMembers(): Promise<TeamMembers> {
  return parseTeamMembers(await adminRequest('GET', '/api/admin/members'))
}

/** Changes a member's role. The server refuses with 409 when it would leave the team without an owner. */
export async function setMemberRole(accountId: string, role: CollabRole): Promise<void> {
  await adminRequest('PUT', `/api/admin/members/${encodeURIComponent(accountId)}`, { role })
}

/** Removes a member. The server refuses with 409 for the only owner. */
export async function removeMember(accountId: string): Promise<void> {
  await adminRequest('DELETE', `/api/admin/members/${encodeURIComponent(accountId)}`)
}

export async function listTeamInvites(): Promise<TeamInvite[]> {
  return parseTeamInvites(await adminRequest('GET', '/api/admin/invites'))
}

/** How many people one invite link takes and for how long it works: what the Members tab tells the owner. */
export const inviteMaxUses = 20
export const inviteValidHours = 7 * 24

/** Makes an invite link for a role. Without these limits the team server makes a link for one person. */
export async function createTeamInvite(role: 'viewer' | 'operator'): Promise<{ link: string }> {
  const answer = await adminRequest('POST', '/api/admin/invites', { role, max_uses: inviteMaxUses, expires_hours: inviteValidHours })
  const link = isRecord(answer) ? readText(answer.link) : ''
  if (link.length === 0) throw new Error('The Studio server made the invite without a link')
  return { link }
}

export async function revokeTeamInvite(inviteId: string): Promise<void> {
  await adminRequest('DELETE', `/api/admin/invites/${encodeURIComponent(inviteId)}`)
}

export async function listTeamSecrets(): Promise<TeamSecret[]> {
  return parseTeamSecrets(await adminRequest('GET', '/api/admin/secrets'))
}
