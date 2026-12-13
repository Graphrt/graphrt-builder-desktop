import type { ReactNode } from 'react'
import { Icon, joinClassNames } from '@/components/ui'

/** A short message in a card: `warn` (yellow, to read first), `info` or `error`. */
export function Notice({ tone, children, role }: { tone: 'warn' | 'info' | 'error'; children: ReactNode; role?: 'alert' | 'status' }) {
  const toneClassNames = {
    warn: 'border-amber-line bg-amber-soft text-amber-strong',
    info: 'border-line bg-subtle text-ink-2',
    error: 'border-danger-line bg-danger-soft text-danger',
  }[tone]
  return (
    <div role={role ?? (tone === 'error' ? 'alert' : undefined)} className={joinClassNames('flex items-start gap-2.5 rounded-xl border p-3 text-[13px] leading-normal', toneClassNames)}>
      <Icon name={tone === 'info' ? 'info' : 'alert'} size={16} className="mt-0.5 shrink-0" />
      <div className="min-w-0">{children}</div>
    </div>
  )
}
