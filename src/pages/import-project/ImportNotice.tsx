import { Icon } from '@/components/ui'
import { useT } from '@/i18n'

/** A problem of a step: what happened, what to do, and the technical detail small underneath. */
export function ImportNotice({ title, hint, detail }: { title: string; hint?: string; detail?: string | null }) {
  const t = useT().projects
  return (
    <div role="alert" className="flex items-start gap-3 rounded-xl border border-danger-line bg-danger-tint p-3">
      <Icon name="alert" size={18} className="mt-0.5 shrink-0 text-danger" />
      <div className="flex min-w-0 flex-col gap-1">
        <span className="font-semibold text-danger">{title}</span>
        {hint && <span className="text-[13px] text-body">{hint}</span>}
        {detail && (
          <span className="text-[12px] break-words text-muted">
            {t.failDetails}: <code className="font-mono">{detail}</code>
          </span>
        )}
      </div>
    </div>
  )
}
