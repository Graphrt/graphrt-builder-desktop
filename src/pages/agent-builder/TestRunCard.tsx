import type { TestRunReport, TestStepState, TestRunStatus } from '@/api/testRunTypes'
import { Badge, Button, Spinner, type BadgeTone } from '@/components/ui'
import { messages } from '@/i18n'
import { assistantBlockClassNames } from './ChatBubbles'
import type { TestRunState } from './useTestRun'

const statusTones: Record<TestRunStatus, BadgeTone> = { passed: 'ok', failed: 'danger', paused: 'amber', not_run: 'amber' }

const stepTones: Record<TestStepState, BadgeTone> = {
  ran: 'ok',
  fixture: 'brand',
  dry_run: 'brand',
  approval_skipped: 'neutral',
  failed: 'danger',
  not_reached: 'neutral',
  not_used: 'neutral',
}

function statusLabel(status: TestRunStatus): string {
  const text = messages().builder.testRun
  return { passed: text.statusPassed, failed: text.statusFailed, paused: text.statusPaused, not_run: text.statusNotRun }[status]
}

function stepLabel(state: TestStepState): string {
  const text = messages().builder.testRun
  return {
    ran: text.stepRan,
    fixture: text.stepFixture,
    dry_run: text.stepDryRun,
    approval_skipped: text.stepApprovalSkipped,
    failed: text.stepFailed,
    not_reached: text.stepNotReached,
    not_used: text.stepNotUsed,
  }[state]
}

/** What the test did, in one sentence: sample or real data, and where the sample is from. */
function introOf(report: TestRunReport): string {
  const text = messages().builder.testRun
  if (report.mode === 'real') return text.introReal
  return report.inputSource ? text.introSampleFrom(report.inputSource) : text.introSample
}

const sectionTitleClassNames = 'm-0 text-[12px] font-semibold tracking-wide text-muted uppercase'
const previewClassNames = 'm-0 max-h-48 overflow-auto rounded-lg border border-line bg-surface px-3 py-2 text-[13px] leading-[1.5] whitespace-pre-wrap text-ink'

interface TestRunCardProps {
  state: TestRunState
  /** "Continue to try it": opens the screen where the person tries the agent. */
  onContinue: () => void
  /** "Fix it in chat": puts a request in the chat box, left for the person to send. */
  onFixInChat: (request: string) => void
  /** Runs the test again, on sample data or on real data. */
  onRun: (mode: 'fixture' | 'real') => void
}

function RunningBody({ state }: { state: Extract<TestRunState, { phase: 'running' }> }) {
  const text = messages().builder.testRun
  return (
    <div className="flex items-center gap-3">
      <Spinner />
      <span className="text-[14px] text-body">{state.progress ? `${state.progress}…` : state.mode === 'real' ? text.tryingReal : text.tryingSample}</span>
    </div>
  )
}

function ReportBody({ report }: { report: TestRunReport }) {
  const text = messages().builder.testRun
  const stillFailing = report.status === 'failed' && report.fixAttempts >= 2
  return (
    <>
      <p className="m-0 leading-[1.55]">{introOf(report)}</p>
      <div className="flex items-center gap-2">
        <Badge tone={statusTones[report.status]}>{statusLabel(report.status)}</Badge>
      </div>
      {report.status === 'paused' && <p className="m-0 text-[13px] text-body">{text.pausedNote}</p>}
      {report.error && report.status !== 'passed' && (
        <p role="alert" className="m-0 text-[13px] leading-[1.5] text-danger">
          {report.status === 'not_run' ? text.couldNotRun(report.error) : report.error}
        </p>
      )}
      {report.fixAttempts > 0 && (
        <div className="flex flex-col gap-1 rounded-lg bg-brand-tint px-3 py-2 text-[13px] text-brand-strong">
          <span>{report.fixAttempts === 1 ? text.fixedOnce : text.fixedTimes(report.fixAttempts)}</span>
          {report.fixes.map((fix) => (
            <span key={fix} className="text-body">
              · {fix}
            </span>
          ))}
          {stillFailing && <span className="text-danger">{text.stillFailing}</span>}
        </div>
      )}
      {report.status !== 'not_run' && (
        <section aria-label={text.result} className="flex flex-col gap-1.5">
          <h4 className={sectionTitleClassNames}>{text.result}</h4>
          {report.output.length > 0 ? (
            report.output.map((field) => (
              <pre key={field.name} className={previewClassNames}>
                {field.text}
              </pre>
            ))
          ) : (
            <span className="text-[13px] text-muted">{text.noResult}</span>
          )}
        </section>
      )}
      {report.wouldSend.length > 0 && (
        <section aria-label={text.wouldSend} className="flex flex-col gap-1.5">
          <h4 className={sectionTitleClassNames}>{text.wouldSend}</h4>
          {report.wouldSend.map((send) => (
            <div key={send.stepId} className="flex flex-col gap-1.5 rounded-lg border border-brand-line bg-brand-tint p-3">
              <div className="flex items-center justify-between gap-2">
                <b className="text-[13px] font-semibold">{send.title}</b>
                <Badge tone="brand">{text.notSent}</Badge>
              </div>
              <pre className={previewClassNames}>{send.preview}</pre>
            </div>
          ))}
        </section>
      )}
      {report.steps.length > 0 && (
        <details className="text-[13px]">
          <summary className="cursor-pointer font-medium text-ink-2">
            {text.steps} ({report.steps.length})
          </summary>
          <ul className="m-0 mt-2 flex list-none flex-col gap-1.5 p-0">
            {report.steps.map((step) => (
              <li key={step.id} className="flex items-center justify-between gap-2">
                <span className="truncate">{step.title}</span>
                <Badge tone={stepTones[step.state]}>{stepLabel(step.state)}</Badge>
              </li>
            ))}
          </ul>
        </details>
      )}
      <span className="text-[12px] text-muted">{text.modelCalls(report.modelCalls.agent, report.modelCalls.builder)}</span>
    </>
  )
}

/** The request the person can send to fix a test that did not work: what went wrong, or an opening to finish. */
function fixRequestOf(report: TestRunReport): string {
  const text = messages().builder.testRun
  return report.status !== 'passed' && report.error ? text.fixDraftWithError(report.error) : text.fixDraft
}

/**
 * The "Test run" card in the builder chat: what the agent made on example input, what it would
 * have sent (never sent), the steps it ran and what the test cost in model calls, with the
 * next actions: "Continue to try it", "Fix it in chat" and "Run with real data".
 */
export function TestRunCard({ state, onContinue, onFixInChat, onRun }: TestRunCardProps) {
  const text = messages().builder.testRun
  if (state.phase === 'idle') return null
  const mode = state.phase === 'done' ? state.report.mode : state.mode
  return (
    <section aria-label={text.title} className={`${assistantBlockClassNames} gap-3 rounded-xl border border-brand-line bg-surface px-4 py-3.5`}>
      <header className="flex items-center gap-2">
        <span aria-hidden="true" className="size-2 rounded-full bg-brand" />
        <h3 className="m-0 text-[14px] font-semibold text-brand-strong">{text.title}</h3>
      </header>
      {state.phase === 'running' && <RunningBody state={state} />}
      {state.phase === 'error' && (
        <p role="alert" className="m-0 text-[13px] text-danger">
          {text.couldNotRun(state.message)}
        </p>
      )}
      {state.phase === 'done' && <ReportBody report={state.report} />}
      <div className="flex flex-wrap items-center gap-2">
        {state.phase === 'done' && (
          <>
            <Button size="sm" onClick={onContinue}>
              {text.continueTrying}
            </Button>
            <Button size="sm" variant="secondary" onClick={() => onFixInChat(fixRequestOf(state.report))}>
              {text.fixInChat}
            </Button>
          </>
        )}
        {state.phase === 'error' && (
          <Button size="sm" variant="secondary" onClick={() => onRun('fixture')}>
            {text.runSample}
          </Button>
        )}
        {state.phase === 'done' && mode === 'fixture' && (
          <Button size="sm" variant="ghost" onClick={() => onRun('real')} title={text.runRealHint}>
            {text.runReal}
          </Button>
        )}
        {state.phase === 'done' && mode === 'real' && (
          <Button size="sm" variant="ghost" onClick={() => onRun('fixture')}>
            {text.runSample}
          </Button>
        )}
      </div>
    </section>
  )
}
