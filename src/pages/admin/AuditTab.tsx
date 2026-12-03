import { useState, type FormEvent } from 'react'
import { AdminRequestError } from '@/api/adminHttp'
import { auditExportUrl, fetchAuditPage, type AuditEntry, type AuditOutcome } from '@/api/adminAudit'
import { Badge, Button, buttonClassNames, type BadgeTone } from '@/components/ui'
import { useAsyncData } from '@/hooks/useAsyncData'
import { describeError } from '@/lib/agentDisplay'
import { formatDateTime, useT } from '@/i18n'
import { AdminCard, AdminLoadError } from './AdminParts'
import { auditActionGroups, emptyAuditFilterForm, isDateRangeBackwards, toAuditOutcome, toAuditQuery, type AuditFilterForm } from './auditFilters'

const fieldClassNames = 'h-9 min-w-0 rounded-lg border border-line-strong bg-surface px-2.5 text-[13px] text-ink'

const outcomeTones: Record<AuditOutcome, BadgeTone> = { ok: 'ok', denied: 'amber', failed: 'danger' }

/** The word of an action group (`secret.` becomes "Secrets"); the raw action when it is not a known group. */
function useActionLabel(): (action: string) => { label: string; detail: string } {
  const groups = useT().admin.audit.actionGroups
  return (action) => {
    const prefix = Object.keys(groups).find((candidate) => action.startsWith(candidate))
    return prefix ? { label: groups[prefix as keyof typeof groups], detail: action } : { label: action, detail: '' }
  }
}

function AuditRow({ entry }: { entry: AuditEntry }) {
  const t = useT().admin.audit
  const describeAction = useActionLabel()
  const action = describeAction(entry.action)
  return (
    <tr className="border-b border-chip last:border-b-0">
      <td className="whitespace-nowrap py-2.5 pr-4 text-[13px] text-body">{formatDateTime(new Date(entry.atMs), { dateStyle: 'medium', timeStyle: 'short' })}</td>
      <td className="max-w-[240px] truncate py-2.5 pr-4" title={entry.actor}>
        {entry.actor || t.unknownActor}
        {entry.actorRole && <span className="ml-1.5 text-[12px] text-muted">{entry.actorRole}</span>}
      </td>
      <td className="py-2.5 pr-4">
        <span className="font-medium">{action.label}</span>
        {action.detail && <span className="ml-1.5 font-mono text-[12px] text-muted">{action.detail}</span>}
      </td>
      <td className="max-w-[220px] truncate py-2.5 pr-4 font-mono text-[12px]" title={entry.target ?? ''}>
        {entry.target ?? ''}
      </td>
      <td className="py-2.5">
        <Badge tone={outcomeTones[entry.outcome]}>{t.outcomes[entry.outcome]}</Badge>
      </td>
    </tr>
  )
}

/** The filter form: nothing is asked of the server until "Show" is pressed. */
function AuditFilters({ form, onChange, onApply, onClear, exportHref }: { form: AuditFilterForm; onChange: (next: AuditFilterForm) => void; onApply: () => void; onClear: () => void; exportHref: string }) {
  const t = useT().admin.audit
  const isBackwards = isDateRangeBackwards(form)
  function submit(event: FormEvent) {
    event.preventDefault()
    if (!isBackwards) onApply()
  }
  const label = 'flex min-w-0 flex-col gap-1 text-[13px] font-medium'
  return (
    <form onSubmit={submit} aria-label={t.filters} className="flex flex-col gap-3">
      <div className="grid grid-cols-[repeat(auto-fit,minmax(180px,1fr))] gap-3">
        <label className={label}>
          {t.since}
          <input type="date" value={form.since} onChange={(event) => onChange({ ...form, since: event.target.value })} className={fieldClassNames} />
        </label>
        <label className={label}>
          {t.until}
          <input type="date" value={form.until} onChange={(event) => onChange({ ...form, until: event.target.value })} className={fieldClassNames} />
        </label>
        <label className={label}>
          {t.actor}
          <input type="text" value={form.actor} placeholder={t.actorPlaceholder} onChange={(event) => onChange({ ...form, actor: event.target.value })} className={fieldClassNames} />
        </label>
        <label className={label}>
          {t.action}
          <select value={form.action} onChange={(event) => onChange({ ...form, action: event.target.value })} className={fieldClassNames}>
            <option value="">{t.anyAction}</option>
            {auditActionGroups.map((group) => (
              <option key={group} value={group}>
                {t.actionGroups[group]}
              </option>
            ))}
          </select>
        </label>
        <label className={label}>
          {t.outcome}
          <select value={form.outcome} onChange={(event) => onChange({ ...form, outcome: toAuditOutcome(event.target.value) })} className={fieldClassNames}>
            <option value="">{t.anyOutcome}</option>
            {(['ok', 'denied', 'failed'] as const).map((outcome) => (
              <option key={outcome} value={outcome}>
                {t.outcomes[outcome]}
              </option>
            ))}
          </select>
        </label>
      </div>
      {isBackwards && (
        <p role="alert" className="m-0 text-[13px] text-danger">
          {t.dateOrder}
        </p>
      )}
      <div className="flex flex-wrap items-center gap-2">
        <Button type="submit" disabled={isBackwards}>
          {t.apply}
        </Button>
        <Button variant="ghost" onClick={onClear}>
          {t.clear}
        </Button>
        <a href={exportHref} download title={t.exportHint} className={buttonClassNames('secondary', 'md', 'ml-auto')}>
          {t.export}
        </a>
      </div>
    </form>
  )
}

/** Activity log: a read-only table of what people did in the team, with filters, pages and an export. */
export function AuditTab() {
  const t = useT().admin
  const [form, setForm] = useState<AuditFilterForm>(emptyAuditFilterForm)
  const [applied, setApplied] = useState<AuditFilterForm>(emptyAuditFilterForm)
  /** The cursor of each page shown so far: the last one is the page on screen; the first is the newest page. */
  const [cursors, setCursors] = useState<Array<string | undefined>>([undefined])
  const cursor = cursors[cursors.length - 1]
  const appliedQuery = toAuditQuery(applied)
  const queryKey = JSON.stringify(appliedQuery)
  const page = useAsyncData(() => fetchAuditPage({ ...appliedQuery, cursor }), [queryKey, cursor])
  const hasFilters = Object.keys(appliedQuery).length > 0

  function apply() {
    setApplied(form)
    setCursors([undefined])
  }

  function clear() {
    setForm(emptyAuditFilterForm)
    setApplied(emptyAuditFilterForm)
    setCursors([undefined])
  }

  const isNotAvailable = page.error instanceof AdminRequestError && page.error.status === 404
  const entries = page.data?.entries ?? []
  const nextCursor = page.data?.nextCursor ?? null

  return (
    <AdminCard title={t.audit.title} intro={t.audit.intro}>
      <AuditFilters form={form} onChange={setForm} onApply={apply} onClear={clear} exportHref={auditExportUrl(appliedQuery)} />
      {isNotAvailable && (
        <p role="status" className="m-0 rounded-[12px] border border-line bg-subtle px-4 py-3 leading-normal text-ink-2">
          {t.audit.notAvailable}
        </p>
      )}
      {page.error && !isNotAvailable && <AdminLoadError error={new Error(describeError(page.error))} onRetry={() => void page.reload()} />}
      {page.data === null && !page.error && <p className="m-0 text-muted">{t.loading}</p>}
      {page.data && entries.length === 0 && <p className="m-0 text-muted">{hasFilters ? t.audit.empty : t.audit.emptyNoEntries}</p>}
      {entries.length > 0 && (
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
              {entries.map((entry) => (
                <AuditRow key={entry.seq} entry={entry} />
              ))}
            </tbody>
          </table>
        </div>
      )}
      {(cursors.length > 1 || nextCursor) && (
        <div className="flex flex-wrap items-center justify-between gap-2">
          <Button variant="secondary" size="sm" disabled={cursors.length === 1} onClick={() => setCursors((current) => current.slice(0, -1))}>
            {t.audit.newer}
          </Button>
          <span className="text-[13px] text-muted">{t.audit.pageOf(cursors.length)}</span>
          <Button variant="secondary" size="sm" disabled={!nextCursor} onClick={() => nextCursor && setCursors((current) => [...current, nextCursor])}>
            {t.audit.older}
          </Button>
        </div>
      )}
    </AdminCard>
  )
}
