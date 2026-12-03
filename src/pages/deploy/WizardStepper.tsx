import { Icon, joinClassNames } from '@/components/ui'
import { messages } from '@/i18n'

/** "1 Where · 2 Provider · 3 Review" in one row: done steps get a check, the active one is dark. */
export function WizardStepper({ labels, activeIndex, isFailed = false }: { labels: readonly string[]; activeIndex: number; isFailed?: boolean }) {
  return (
    <ol aria-label={messages().deploy.steps} className="m-0 flex list-none flex-nowrap items-center gap-2 overflow-x-auto p-0">
      {labels.map((label, index) => {
        const isDone = index < activeIndex
        const isActive = index === activeIndex
        const hasFailed = isActive && isFailed
        return (
          <li key={label} aria-current={isActive ? 'step' : undefined} className="flex shrink-0 items-center gap-2">
            {index > 0 && <span aria-hidden="true" className="h-px w-8 bg-line-strong" />}
            <span
              className={joinClassNames(
                'flex size-6 items-center justify-center rounded-full text-[12px] font-semibold',
                hasFailed ? 'bg-danger text-inverse' : isActive ? 'bg-ink text-inverse' : isDone ? 'bg-ok text-inverse' : 'bg-chip text-muted',
              )}
            >
              {isDone ? <Icon name="check" size={12} /> : hasFailed ? <Icon name="close" size={12} /> : index + 1}
            </span>
            <span className={joinClassNames('text-[13px]', isActive ? 'font-semibold text-ink' : 'text-body')}>{label}</span>
          </li>
        )
      })}
    </ol>
  )
}
