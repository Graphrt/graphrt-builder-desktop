import { Icon, VisuallyHidden, joinClassNames } from '@/components/ui'
import { useT } from '@/i18n'

export type ImportStage = 'folder' | 'check' | 'import'

/**
 * "Step 2 of 3" as three numbered markers joined by a line: a done step is a teal check, the
 * current one a filled ink number marked `aria-current="step"`, the next ones an outlined number.
 * Not clickable (Back is in the step itself).
 */
export function ImportStepper({ stage }: { stage: ImportStage }) {
  const t = useT().projects
  const stages: Array<{ key: ImportStage; label: string; hint: string }> = [
    { key: 'folder', label: t.stepFolder, hint: t.stepFolderHint },
    { key: 'check', label: t.stepCheck, hint: t.stepCheckHint },
    { key: 'import', label: t.stepImport, hint: t.stepImportHint },
  ]
  const current = stages.findIndex((candidate) => candidate.key === stage)
  return (
    <div className="flex flex-col gap-3 border-b border-line pb-5">
      <span className="text-[12px] font-semibold text-brand-strong">{t.stepOf(current + 1, stages.length)}</span>
      <ol aria-label={t.stepsLabel} className="m-0 flex list-none items-start p-0">
        {stages.map((candidate, index) => {
          const isDone = index < current
          const isCurrent = index === current
          const isLast = index === stages.length - 1
          return (
            <li key={candidate.key} aria-current={isCurrent ? 'step' : undefined} className={joinClassNames('flex min-w-0 items-start gap-3', isLast ? 'flex-none' : 'flex-1')}>
              <span
                aria-hidden="true"
                className={joinClassNames(
                  'box-border flex size-8 shrink-0 items-center justify-center rounded-full border text-[13px] font-semibold transition-colors motion-reduce:transition-none',
                  isCurrent && 'border-ink bg-ink text-inverse',
                  isDone && 'border-teal bg-teal text-ink',
                  !isCurrent && !isDone && 'border-line-heavy bg-surface text-muted',
                )}
              >
                {isDone ? <Icon name="check" size={16} strokeWidth={3} /> : index + 1}
              </span>
              <span className={joinClassNames('min-w-0 flex-col pt-0.5', isCurrent ? 'flex' : 'hidden sm:flex')}>
                <span className={joinClassNames('truncate text-[14px]', isCurrent ? 'font-semibold text-ink' : isDone ? 'font-medium text-ink-2' : 'font-medium text-muted')}>
                  {candidate.label}
                  {isDone && <VisuallyHidden>, {t.stepDone}</VisuallyHidden>}
                </span>
                <span className="hidden truncate text-[12px] text-muted sm:block">{candidate.hint}</span>
              </span>
              {!isLast && <span aria-hidden="true" className={joinClassNames('mt-4 hidden h-0.5 min-w-4 flex-1 rounded-full sm:block', isDone ? 'bg-teal' : 'bg-line')} />}
            </li>
          )
        })}
      </ol>
    </div>
  )
}
