import { Icon, Spinner, joinClassNames } from '@/components/ui'
import { useT } from '@/i18n'
import type { ProgressStep } from './importSteps'

/** The marker of one step: a spinner while it runs, a check when done, a cross when it failed, an empty ring while it waits. */
function StepMarker({ status }: { status: ProgressStep['status'] }) {
  if (status === 'running') return <Spinner />
  return (
    <span
      aria-hidden="true"
      className={joinClassNames(
        'box-border flex size-5 shrink-0 items-center justify-center rounded-full border-2',
        status === 'done' && 'border-ok bg-ok text-inverse',
        status === 'failed' && 'border-danger bg-danger text-inverse',
        status !== 'done' && status !== 'failed' && 'border-line-heavy',
      )}
    >
      {status === 'done' && <Icon name="check" size={12} strokeWidth={3} />}
      {status === 'failed' && <Icon name="close" size={12} strokeWidth={3} />}
    </span>
  )
}

/** Step 3: each plugin, then the agent, with its state. */
export function ProgressList({ steps }: { steps: ProgressStep[] }) {
  const t = useT().projects
  return (
    <ul aria-label={t.stepImport} className="m-0 flex list-none flex-col gap-2 p-0">
      {steps.map((step) => (
        <li
          key={step.key}
          className={joinClassNames('flex flex-col gap-1 rounded-xl border p-3.5', step.status === 'failed' ? 'border-danger-line bg-danger-tint' : 'border-line bg-subtle')}
        >
          <span className="flex items-center gap-3">
            <StepMarker status={step.status} />
            <span className="min-w-0 flex-1 font-medium text-ink">
              {step.environment && step.plugin ? t.progressEnvironment(step.environment, step.plugin) : step.plugin ? t.progressPlugin(step.plugin) : t.progressAgent}
            </span>
            {step.status === 'done' && <span className="text-[13px] font-medium text-ok-strong">{t.progressDone}</span>}
            {step.status === 'failed' && <span className="text-[13px] font-medium text-danger">{t.progressFailed}</span>}
          </span>
          {step.environment && step.status === 'running' && <span className="pl-8 text-[13px] text-body">{t.progressEnvironmentHint}</span>}
          {step.error && <span className="pl-8 text-[13px] text-danger">{step.error}</span>}
        </li>
      ))}
    </ul>
  )
}
