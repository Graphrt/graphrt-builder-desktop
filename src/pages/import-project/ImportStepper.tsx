import { VisuallyHidden, joinClassNames } from '@/components/ui'
import { useT } from '@/i18n'

export type ImportStage = 'folder' | 'check' | 'import'

/**
 * "Step 2 of 3" with one bar per step, like the welcome wizard (`welcome/WizardProgress`): done
 * steps are brand, the current one is ink and marked `aria-current="step"`. Not clickable.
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
    <div className="flex flex-col gap-2 border-b border-line pb-6">
      <span className="text-[12px] font-semibold text-brand-strong">{t.stepOf(current + 1, stages.length)}</span>
      <ol aria-label={t.stepsLabel} className="m-0 grid list-none grid-cols-3 gap-1.5 p-0">
        {stages.map((candidate, index) => {
          const isDone = index < current
          const isCurrent = index === current
          return (
            <li key={candidate.key} aria-current={isCurrent ? 'step' : undefined} className="flex min-w-0 flex-col gap-1.5">
              <span aria-hidden="true" className={joinClassNames('h-1.5 rounded-full transition-colors motion-reduce:transition-none', isCurrent ? 'bg-ink' : isDone ? 'bg-brand' : 'bg-line')} />
              <span className="flex min-w-0 flex-col">
                <span className={joinClassNames('truncate text-[12px]', isCurrent ? 'font-semibold text-ink' : isDone ? 'font-medium text-ink-2' : 'text-muted')}>
                  {candidate.label}
                  {isDone && <VisuallyHidden>, {t.stepDone}</VisuallyHidden>}
                </span>
                <span className="truncate text-[11px] text-muted">{candidate.hint}</span>
              </span>
            </li>
          )
        })}
      </ol>
    </div>
  )
}
