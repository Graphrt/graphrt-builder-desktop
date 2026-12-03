import { Spinner, StatusDot } from '@/components/ui'
import { useT } from '@/i18n'
import type { ProgressStep } from './importSteps'

/** Step 3: each plugin, then the agent, with its state. */
export function ProgressList({ steps }: { steps: ProgressStep[] }) {
  const t = useT().projects
  return (
    <ul aria-label={t.stepImport} className="m-0 flex list-none flex-col gap-2 p-0">
      {steps.map((step) => (
        <li key={step.key} className="flex flex-col gap-0.5">
          <span className="flex items-center gap-2">
            {step.status === 'running' ? <Spinner /> : <StatusDot tone={step.status === 'done' ? 'ok' : step.status === 'failed' ? 'danger' : 'paused'} />}
            <span className="font-medium">{step.environment && step.plugin ? t.progressEnvironment(step.environment, step.plugin) : step.plugin ? t.progressPlugin(step.plugin) : t.progressAgent}</span>
            {step.status === 'done' && <span className="text-[12px] text-ok-strong">{t.progressDone}</span>}
            {step.status === 'failed' && <span className="text-[12px] text-danger">{t.progressFailed}</span>}
          </span>
          {step.environment && step.status === 'running' && <span className="pl-5 text-[13px] text-ink-2">{t.progressEnvironmentHint}</span>}
          {step.error && <span className="pl-5 text-[13px] text-danger">{step.error}</span>}
        </li>
      ))}
    </ul>
  )
}
