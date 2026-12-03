import type { CollabMember, CollabRole } from '@/api/collabTypes'

/**
 * Rules of the Admin page's Members tab. Who sees the page is `useAdminAccess`.
 */

/** The roles an owner can give, from the most to the least trusted. */
export const assignableRoles: readonly CollabRole[] = ['viewer', 'operator', 'owner']

/** What happens when an owner picks a new role for a member, or removes them. */
export type MemberChangePlan =
  /** Nothing to change. */
  | { kind: 'none' }
  /** Safe: do it right away. */
  | { kind: 'direct' }
  /** Ask first: removing someone, or taking away an owner's role. */
  | { kind: 'confirm'; isSelf: boolean }
  /** The team would be left without an owner: refuse and explain. */
  | { kind: 'last-owner' }

/**
 * Decides how to handle a role change or a removal (`newRole` null) of `member`.
 *
 * - The only owner can neither leave nor be demoted: a team always keeps an owner.
 * - Removing anyone, and demoting an owner, asks for a confirmation first.
 * - Moving up, or between viewer and operator, is done at once.
 *
 * @param members - Everyone in the team (CollabMember[])
 * @param member - The person being changed (CollabMember)
 * @param newRole - Their new role, or null to remove them (CollabRole | null)
 * @param currentAccountId - Who is making the change, to flag a change of their own role (string | null)
 */
export function planMemberChange(members: readonly CollabMember[], member: CollabMember, newRole: CollabRole | null, currentAccountId: string | null): MemberChangePlan {
  if (newRole === member.role) return { kind: 'none' }
  const isLosingOwner = member.role === 'owner' && newRole !== 'owner'
  const ownerCount = members.filter((candidate) => candidate.role === 'owner').length
  if (isLosingOwner && ownerCount <= 1) return { kind: 'last-owner' }
  if (newRole === null || isLosingOwner) return { kind: 'confirm', isSelf: member.id === currentAccountId }
  return { kind: 'direct' }
}
