import type { ReactNode } from 'react'
import { Link } from 'react-router-dom'
import { Button, joinClassNames, pillTabClassNames } from '@/components/ui'
import { adminTabPath, adminTabs, type AdminTab } from '@/routes'
import { useT } from '@/i18n'

/** Card grid of the Admin page: two or three wide cards per row, never narrow columns. */
export const adminGridClassNames = 'grid grid-cols-[repeat(auto-fill,minmax(300px,1fr))] gap-4'

/** One white card with a heading; the same frame on every tab. */
export function AdminCard({ title, intro, actions, children, className }: { title: string; intro?: string; actions?: ReactNode; children: ReactNode; className?: string }) {
  return (
    <section aria-label={title} className={joinClassNames('flex min-w-0 flex-col gap-3.5 rounded-[14px] border border-line bg-surface p-[18px]', className)}>
      <div className="flex flex-wrap items-start justify-between gap-x-4 gap-y-2">
        <div className="flex min-w-0 flex-[1_1_240px] flex-col gap-1">
          <h2 className="m-0 text-[16px] font-semibold">{title}</h2>
          {intro && <p className="m-0 max-w-[70ch] leading-normal text-body">{intro}</p>}
        </div>
        {actions}
      </div>
      {children}
    </section>
  )
}

/** A number with a label under it: "12" / "Runs this month". */
export function StatCard({ label, value, detail }: { label: string; value: string; detail: string }) {
  return (
    <div className="flex min-w-0 flex-col gap-1 rounded-[14px] border border-line bg-surface p-[18px]">
      <span className="text-[13px] font-medium text-body">{label}</span>
      <span className="text-[30px] font-semibold leading-tight tracking-[-0.5px] tabular-nums">{value}</span>
      <span className="text-[12px] text-muted">{detail}</span>
    </div>
  )
}

/** The three tabs, as links so each deep-links and survives a refresh. */
export function AdminTabBar({ activeTab }: { activeTab: AdminTab }) {
  const t = useT().admin
  return (
    <nav aria-label={t.tabsLabel} className="flex flex-wrap gap-2">
      {adminTabs.map((tab) => (
        <Link key={tab} to={adminTabPath(tab)} aria-current={tab === activeTab ? 'page' : undefined} className={pillTabClassNames(tab === activeTab)}>
          {t.tabs[tab]}
        </Link>
      ))}
    </nav>
  )
}

/** A read that failed: what went wrong, and a button to try again. */
export function AdminLoadError({ error, onRetry }: { error: Error; onRetry: () => void }) {
  const t = useT().admin
  return (
    <div role="alert" className="flex flex-wrap items-center gap-3 rounded-[12px] border border-danger-line bg-danger-tint px-4 py-3 text-danger-deep">
      <span className="min-w-0 flex-[1_1_240px] leading-normal">{t.couldNotLoad(error.message)}</span>
      <Button variant="secondary" size="sm" onClick={onRetry}>
        {t.tryAgain}
      </Button>
    </div>
  )
}

/** The question before something that cannot be undone, or that the person may not mean. */
export function ConfirmDialog({
  title,
  body,
  confirmLabel,
  cancelLabel,
  onConfirm,
  onCancel,
  isBusy = false,
}: {
  title: string
  body: string
  confirmLabel: string
  /** Absent: a notice with one button (the only owner cannot be changed). */
  cancelLabel?: string
  onConfirm: () => void
  onCancel: () => void
  isBusy?: boolean
}) {
  return (
    <div role="alertdialog" aria-modal="true" aria-label={title} className="fixed inset-0 z-50 box-border flex items-center justify-center overflow-y-auto bg-[rgba(24,24,27,0.45)] p-6" onClick={onCancel}>
      <div className="flex w-full max-w-[440px] flex-col gap-3 rounded-2xl bg-surface p-5 shadow-xl" onClick={(event) => event.stopPropagation()}>
        <h2 className="m-0 text-[17px] font-semibold">{title}</h2>
        <p className="m-0 leading-normal text-body">{body}</p>
        <div className="mt-1 flex flex-wrap justify-end gap-2">
          {cancelLabel && (
            <Button variant="secondary" onClick={onCancel} disabled={isBusy}>
              {cancelLabel}
            </Button>
          )}
          <Button variant={cancelLabel ? 'danger' : 'primary'} onClick={onConfirm} disabled={isBusy}>
            {confirmLabel}
          </Button>
        </div>
      </div>
    </div>
  )
}
