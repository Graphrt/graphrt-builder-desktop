import type { ReactNode } from 'react'
import { useCanChange } from '@/hooks/useCanChange'

interface ChangeGuardProps {
  /** The agent the content changes, so its sharing role counts; leave out for things that are not about one agent. */
  agentId?: string
  children: ReactNode
}

/**
 * Shows what changes data as it is for someone who may change it, and for someone who may only
 * look (a viewer) as the same content with every button and field switched off plus one plain
 * sentence saying why. Reading stays possible. The check is `useCanChange`, the one place that
 * knows the role.
 */
export function ChangeGuard({ agentId, children }: ChangeGuardProps) {
  const { canChange, reason } = useCanChange(agentId)
  if (canChange) return <>{children}</>
  return (
    <div className="flex flex-col gap-2">
      <p role="note" className="m-0 text-[13px] text-muted">
        {reason}
      </p>
      <fieldset disabled title={reason ?? undefined} className="m-0 min-w-0 border-0 p-0 opacity-70">
        {children}
      </fieldset>
    </div>
  )
}
