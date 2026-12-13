import { Icon, joinClassNames } from '@/components/ui'
import { useT } from '@/i18n'

export type RecordStage = 'setup' | 'login' | 'recording' | 'review' | 'done'

/** The three steps (Where, Do the task, Check and save) as numbered markers; logging in belongs to the first two. */
export function RecordStepper({ stage }: { stage: RecordStage }) {
  const t = useT().browserRecorder
  const labels = [t.stepSetup, t.stepRecord, t.stepReview]
  const current = stage === 'setup' ? 0 : stage === 'login' || stage === 'recording' ? 1 : 2
  const finished = stage === 'done'
  return (
    <ol aria-label={t.stepsLabel} className="m-0 flex list-none items-center gap-3 border-b border-line p-0 pb-5">
      {labels.map((label, index) => {
        const isDone = finished || index < current
        const isCurrent = !finished && index === current
        return (
          <li key={label} aria-current={isCurrent ? 'step' : undefined} className="flex min-w-0 items-center gap-2">
            <span
              aria-hidden="true"
              className={joinClassNames(
                'box-border flex size-7 shrink-0 items-center justify-center rounded-full border text-[12px] font-semibold',
                isCurrent && 'border-ink bg-ink text-inverse',
                isDone && 'border-teal bg-teal text-ink',
                !isCurrent && !isDone && 'border-line-heavy bg-surface text-muted',
              )}
            >
              {isDone ? <Icon name="check" size={14} strokeWidth={3} /> : index + 1}
            </span>
            <span className={joinClassNames('truncate text-[14px]', isCurrent ? 'font-semibold text-ink' : 'font-medium text-muted')}>{label}</span>
            {index < labels.length - 1 && <span aria-hidden="true" className="hidden h-0.5 w-8 rounded-full bg-line sm:block" />}
          </li>
        )
      })}
    </ol>
  )
}
