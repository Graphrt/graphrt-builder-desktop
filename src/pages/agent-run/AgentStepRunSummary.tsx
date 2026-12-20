import { readAgentRun } from '@/lib/agentStepProfile'
import { messages } from '@/i18n'
import type { RunStepView } from './runSteps'

/**
 * What one run of an agent step did, for a business reader: the tools it used in order (and which did not work), why it
 * stopped, and a note when the model saw personal data (`pii_guard: warn`).
 */
export function AgentStepRunSummary({ step }: { step: RunStepView }) {
  const t = messages().agentSteps
  const view = readAgentRun(step.outputs, step.warnings)
  if (!view) return null
  const stopText = view.stop && view.stop !== 'completed' ? t.stop[view.stop] : null
  return (
    <section aria-label={t.runHeading} className="flex flex-col gap-1.5">
      <span className="text-[12px] font-medium text-muted">
        {view.toolCalls.length === 0 ? t.noToolCalls : t.toolCallsHeading(view.toolCalls.length)}
        {view.rounds !== null && ` ${t.rounds(view.rounds)}`}
      </span>
      {view.toolCalls.length > 0 && (
        <ol className="m-0 flex flex-col gap-0.5 pl-5 text-[13px] text-ink">
          {view.toolCalls.map((call, index) => (
            <li key={`${call.label.reference}-${index}`}>
              {call.label.action ? `${call.label.source} · ${call.label.action}` : call.label.source}
              {call.failed && <span className="text-danger">{` (${t.toolCallFailed})`}</span>}
            </li>
          ))}
        </ol>
      )}
      {stopText && <span className="text-[13px] text-body">{stopText}</span>}
      {view.personalData.length > 0 && (
        <div role="note" className="flex flex-col gap-1 rounded-lg border border-amber-line-2 bg-amber-tint px-3 py-2 text-[13px] text-ink">
          <span className="font-medium">{t.personalDataSeen}</span>
          <ul className="m-0 flex list-disc flex-col gap-0.5 pl-5">
            {view.personalData.map((found) => (
              <li key={found}>{found}</li>
            ))}
          </ul>
          <span className="text-[12px] text-body">{t.personalDataHint}</span>
        </div>
      )}
    </section>
  )
}
