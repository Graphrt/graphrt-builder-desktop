import { useState } from 'react'
import { createTeamInvite, listTeamInvites, listTeamMembers, removeMember, revokeTeamInvite, setMemberRole } from '@/api/adminTeam'
import type { CollabMember, CollabRole } from '@/api/collabTypes'
import { Badge, Button, Select } from '@/components/ui'
import { useAsyncData } from '@/hooks/useAsyncData'
import { describeError } from '@/lib/agentDisplay'
import { Avatar } from '@/pages/settings/TeamServerSection'
import { formatDateTime, useT } from '@/i18n'
import { AdminCard, AdminLoadError, ConfirmDialog, adminGridClassNames } from './AdminParts'
import { assignableRoles, planMemberChange } from './adminAccess'

/** A change waiting for the owner's yes: who, and to which role (null removes them). */
interface PendingChange {
  member: CollabMember
  newRole: CollabRole | null
  isSelf: boolean
}

const fieldClassNames = 'h-9 rounded-lg border border-line-strong bg-surface px-2.5 text-[13px] text-ink'

function useRoleNames(): Record<CollabRole, string> {
  return useT().admin.members.roles
}

/** One person: name, email and the role they have, which an owner changes in place. */
function MemberCard({ member, isSelf, isBusy, onChangeRole, onRemove }: { member: CollabMember; isSelf: boolean; isBusy: boolean; onChangeRole: (role: CollabRole) => void; onRemove: () => void }) {
  const t = useT().admin.members
  return (
    <li className="flex min-w-0 flex-col gap-3 rounded-[14px] border border-line bg-surface p-[18px]">
      <div className="flex min-w-0 items-center gap-3">
        <Avatar name={member.name} color={member.color} size={36} />
        <span className="flex min-w-0 flex-col">
          <span className="flex items-center gap-2">
            <span className="truncate font-semibold">{member.name}</span>
            {isSelf && <Badge tone="brand">{t.you}</Badge>}
          </span>
          <span className="truncate text-[13px] text-muted">{member.email ?? ''}</span>
        </span>
      </div>
      <div className="flex flex-wrap items-center gap-2">
        <Select
          ariaLabel={t.roleLabel(member.name)}
          value={member.role}
          disabled={isBusy}
          onChange={(role) => onChangeRole(role as CollabRole)}
          options={assignableRoles.map((role) => ({ value: role, label: t.roles[role] }))}
          className={`${fieldClassNames} min-w-0 flex-[1_1_140px]`}
        />
        <Button variant="danger" size="sm" disabled={isBusy} onClick={onRemove} aria-label={`${t.remove} ${member.name}`}>
          {t.remove}
        </Button>
      </div>
      <span className="text-[12px] text-muted">{t.roleDetails[member.role]}</span>
    </li>
  )
}

/** Makes an invite link for a role and shows it once, ready to copy. */
function InviteCard({ onCreated }: { onCreated: () => void }) {
  const t = useT().admin.members
  const [role, setRole] = useState<'viewer' | 'operator'>('operator')
  const [link, setLink] = useState<string | null>(null)
  const [isCreating, setIsCreating] = useState(false)
  const [isCopied, setIsCopied] = useState(false)
  const [error, setError] = useState<string | null>(null)

  async function create() {
    setIsCreating(true)
    setError(null)
    setIsCopied(false)
    try {
      setLink((await createTeamInvite(role)).link)
      onCreated()
    } catch (createError) {
      setError(t.couldNotSave(describeError(createError)))
    } finally {
      setIsCreating(false)
    }
  }

  async function copy() {
    if (!link) return
    try {
      await navigator.clipboard.writeText(link)
      setIsCopied(true)
    } catch {
      setIsCopied(false)
    }
  }

  return (
    <AdminCard title={t.inviteTitle} intro={t.inviteIntro}>
      <div className="flex flex-wrap items-end gap-3">
        <label className="flex min-w-[180px] flex-col gap-1 text-[13px] font-medium">
          {t.inviteRole}
          <Select
            value={role}
            onChange={(next) => setRole(next === 'viewer' ? 'viewer' : 'operator')}
            options={[
              { value: 'operator', label: t.roles.operator },
              { value: 'viewer', label: t.roles.viewer },
            ]}
            className={fieldClassNames}
          />
        </label>
        <Button onClick={() => void create()} disabled={isCreating}>
          {isCreating ? t.inviteCreating : t.inviteCreate}
        </Button>
      </div>
      {error && (
        <p role="alert" className="m-0 text-danger">
          {error}
        </p>
      )}
      {link && (
        <div className="flex flex-col gap-2 rounded-[12px] border border-line bg-subtle p-3">
          <span className="text-[13px] font-semibold">{t.inviteReady}</span>
          <div className="flex flex-wrap items-center gap-2">
            <input readOnly aria-label={t.inviteReady} value={link} onFocus={(event) => event.target.select()} className={`${fieldClassNames} min-w-0 flex-[1_1_260px] font-mono text-[12px]`} />
            <Button variant="secondary" size="sm" onClick={() => void copy()}>
              {isCopied ? t.copied : t.copy}
            </Button>
          </div>
          <span className="text-[12px] text-muted">{t.inviteHint}</span>
        </div>
      )}
    </AdminCard>
  )
}

/** Invites that can still be used, each one cancellable. */
function OpenInvitesCard({ reloadKey }: { reloadKey: number }) {
  const t = useT().admin.members
  const invites = useAsyncData(() => listTeamInvites(), [reloadKey])
  const roles = useRoleNames()
  const [busyId, setBusyId] = useState<string | null>(null)
  const [error, setError] = useState<string | null>(null)

  async function revoke(inviteId: string) {
    setBusyId(inviteId)
    setError(null)
    try {
      await revokeTeamInvite(inviteId)
      await invites.reload()
    } catch (revokeError) {
      setError(t.couldNotSave(describeError(revokeError)))
    } finally {
      setBusyId(null)
    }
  }

  return (
    <AdminCard title={t.openInvitesTitle}>
      {invites.error && <AdminLoadError error={invites.error} onRetry={() => void invites.reload()} />}
      {error && (
        <p role="alert" className="m-0 text-danger">
          {error}
        </p>
      )}
      {invites.data?.length === 0 && <p className="m-0 text-muted">{t.openInvitesEmpty}</p>}
      {invites.data && invites.data.length > 0 && (
        <ul className="m-0 flex list-none flex-col p-0">
          {invites.data.map((invite) => (
            <li key={invite.id} className="flex flex-wrap items-center justify-between gap-x-4 gap-y-1 border-b border-chip py-2.5 last:border-b-0">
              <span className="flex min-w-0 flex-col">
                <span className="font-medium">{t.inviteLine(roles[invite.role], invite.uses, invite.maxUses)}</span>
                <span className="text-[12px] text-muted">{t.inviteExpires(formatDateTime(new Date(invite.expiresMs), { dateStyle: 'medium' }))}</span>
              </span>
              <Button variant="danger" size="sm" disabled={busyId === invite.id} onClick={() => void revoke(invite.id)}>
                {busyId === invite.id ? t.revoking : t.revoke}
              </Button>
            </li>
          ))}
        </ul>
      )}
    </AdminCard>
  )
}

/** Members: everyone in the team with their role, plus invite links. */
export function MembersTab() {
  const t = useT().admin
  const roles = useRoleNames()
  const team = useAsyncData(() => listTeamMembers(), [])
  const [pending, setPending] = useState<PendingChange | null>(null)
  const [lastOwnerOf, setLastOwnerOf] = useState<CollabMember | null>(null)
  const [busyId, setBusyId] = useState<string | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [invitesVersion, setInvitesVersion] = useState(0)

  const members = team.data?.members ?? []
  const myAccountId = team.data?.meId ?? null

  async function apply(change: PendingChange) {
    setBusyId(change.member.id)
    setError(null)
    try {
      if (change.newRole === null) await removeMember(change.member.id)
      else await setMemberRole(change.member.id, change.newRole)
      await team.reload()
    } catch (applyError) {
      setError(t.members.couldNotSave(describeError(applyError)))
    } finally {
      setBusyId(null)
      setPending(null)
    }
  }

  function request(member: CollabMember, newRole: CollabRole | null) {
    const plan = planMemberChange(members, member, newRole, myAccountId)
    if (plan.kind === 'none') return
    if (plan.kind === 'last-owner') return setLastOwnerOf(member)
    const change = { member, newRole, isSelf: member.id === myAccountId }
    if (plan.kind === 'confirm') return setPending(change)
    void apply(change)
  }

  return (
    <div className="flex flex-col gap-4">
      <AdminCard title={t.members.title} intro={t.members.intro}>
        {team.error && <AdminLoadError error={team.error} onRetry={() => void team.reload()} />}
        {error && (
          <p role="alert" className="m-0 text-danger">
            {error}
          </p>
        )}
        {team.data === null && !team.error && <p className="m-0 text-muted">{t.loading}</p>}
        {team.data && members.length === 0 && <p className="m-0 text-muted">{t.members.noMembers}</p>}
        {members.length > 0 && (
          <ul className={`m-0 list-none p-0 ${adminGridClassNames}`}>
            {members.map((member) => (
              <MemberCard key={member.id} member={member} isSelf={member.id === myAccountId} isBusy={busyId === member.id} onChangeRole={(role) => request(member, role)} onRemove={() => request(member, null)} />
            ))}
          </ul>
        )}
      </AdminCard>
      <div className="grid grid-cols-[repeat(auto-fit,minmax(380px,1fr))] gap-4">
        <InviteCard onCreated={() => setInvitesVersion((version) => version + 1)} />
        <OpenInvitesCard reloadKey={invitesVersion} />
      </div>
      {pending && (
        <ConfirmDialog
          title={
            pending.newRole === null
              ? t.members.confirmTitleRemove(pending.member.name)
              : pending.isSelf
                ? t.members.confirmTitleDemoteSelf(roles[pending.newRole])
                : t.members.confirmTitleDemote(pending.member.name, roles[pending.newRole])
          }
          body={pending.newRole === null ? t.members.confirmBodyRemove : pending.isSelf ? t.members.confirmBodyDemoteSelf : t.members.confirmBodyDemote}
          confirmLabel={pending.newRole === null ? t.members.confirmRemove : t.members.confirmChange}
          cancelLabel={t.members.cancel}
          isBusy={busyId !== null}
          onConfirm={() => void apply(pending)}
          onCancel={() => setPending(null)}
        />
      )}
      {lastOwnerOf && <ConfirmDialog title={t.members.lastOwnerTitle} body={t.members.lastOwnerBody(lastOwnerOf.name)} confirmLabel={t.members.understood} onConfirm={() => setLastOwnerOf(null)} onCancel={() => setLastOwnerOf(null)} />}
    </div>
  )
}
