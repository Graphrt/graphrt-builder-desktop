import { AdminRequestError } from '@/api/adminHttp'
import { fetchStudioChanges, type ChangeOutcome, type StudioChange } from '@/api/adminChanges'
import { Badge, type BadgeTone } from '@/components/ui'
import { useAsyncData } from '@/hooks/useAsyncData'
import { describeError } from '@/lib/agentDisplay'
import { formatDateTime, useT } from '@/i18n'
import { AdminCard, AdminLoadError } from './AdminParts'

const outcomeTones: Record<ChangeOutcome, BadgeTone> = { ok: 'ok', denied: 'amber', failed: 'danger' }

function ChangeRow({ change }: { change: StudioChange }) {
  const t = useT().admin.changes
  const known = Object.keys(t.actions).includes(change.action)
  return (
    <tr className="border-b border-chip last:border-b-0">
      <td className="whitespace-nowrap py-2.5 pr-4 text-[13px] text-body">{formatDateTime(new Date(change.atMs), { dateStyle: 'medium', timeStyle: 'short' })}</td>
      <td className="max-w-[200px] truncate py-2.5 pr-4" title={change.actor}>
        {change.actor || t.unknownActor}
      </td>
      <td className="py-2.5 pr-4 font-medium">{known ? t.actions[change.action as keyof typeof t.actions] : change.action}</td>
      <td className="max-w-[220px] truncate py-2.5 pr-4 font-mono text-[12px]" title={change.target}>
        {change.target}
      </td>
      <td className="py-2.5">
        <Badge tone={outcomeTones[change.outcome]}>{t.outcomes[change.outcome]}</Badge>
      </td>
    </tr>
  )
}

/**
 * Changes made in Studio itself: model keys, secrets and publishing. The team server's log (the card above)
 * does not see them. Hidden on a Studio that does not have the list yet.
 */
export function ChangesCard() {
  const t = useT().admin
  const changes = useAsyncData(() => fetchStudioChanges(), [])
  if (changes.error instanceof AdminRequestError && changes.error.status === 404) return null
  const rows = changes.data ?? []
  return (
    <AdminCard title={t.changes.title} intro={t.changes.intro}>
      {changes.error && <AdminLoadError error={new Error(describeError(changes.error))} onRetry={() => void changes.reload()} />}
      {changes.data === null && !changes.error && <p className="m-0 text-muted">{t.loading}</p>}
      {changes.data && rows.length === 0 && <p className="m-0 text-muted">{t.changes.empty}</p>}
      {rows.length > 0 && (
        <div className="overflow-x-auto">
          <table className="w-full border-collapse text-left">
            <thead>
              <tr className="border-b border-line text-[12px] text-muted">
                <th scope="col" className="pb-2 pr-4 font-medium">{t.audit.columns.when}</th>
                <th scope="col" className="pb-2 pr-4 font-medium">{t.audit.columns.who}</th>
                <th scope="col" className="pb-2 pr-4 font-medium">{t.audit.columns.what}</th>
                <th scope="col" className="pb-2 pr-4 font-medium">{t.audit.columns.target}</th>
                <th scope="col" className="pb-2 font-medium">{t.audit.columns.result}</th>
              </tr>
            </thead>
            <tbody>
              {rows.map((change, index) => (
                <ChangeRow key={`${change.atMs}-${index}`} change={change} />
              ))}
            </tbody>
          </table>
        </div>
      )}
    </AdminCard>
  )
}
