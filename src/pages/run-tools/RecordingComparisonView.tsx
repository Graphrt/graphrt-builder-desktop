import type { RecordingComparison, StepComparison } from '@/api/recordingTypes'
import { useT } from '@/i18n'

function StepRow({ step }: { step: StepComparison }) {
  const t = useT().runTools.recording
  const tone = step.same ? 'text-ok-deep' : 'text-amber-deep'
  const note = step.onlyInFirst ? t.onlyInFirst : step.onlyInSecond ? t.onlyInSecond : step.same ? t.stepSame : t.stepDifferent
  return (
    <li className="flex flex-col gap-2 rounded-lg border border-line bg-canvas p-3">
      <div className="flex flex-wrap items-baseline justify-between gap-2">
        <span className="font-medium">{t.stepName(step.step)}</span>
        <span className={`text-[12px] font-semibold ${tone}`}>{note}</span>
      </div>
      {(step.tokensFirst > 0 || step.tokensSecond > 0) && (
        <span className="text-[12px] text-muted">
          {t.thisRun}: {t.tokens(step.tokensFirst)} · {t.otherRun}: {t.tokens(step.tokensSecond)}
        </span>
      )}
      {step.changes.map((change) => (
        <div key={change.call} className="flex flex-col gap-1.5 text-[13px]">
          <span className="font-medium">{t.callNumber(change.call)}</span>
          {change.sent.length > 0 && (
            <div className="flex flex-col gap-0.5">
              <span className="text-muted">{t.sentDifferently}</span>
              {change.sent.map((line) => (
                <code key={line} className="break-words whitespace-pre-wrap text-[12px]">
                  {line}
                </code>
              ))}
            </div>
          )}
          {change.answer && (
            <div className="grid gap-2 sm:grid-cols-2">
              <div className="flex flex-col gap-0.5">
                <span className="text-muted">{t.thisRun}</span>
                <span className="break-words whitespace-pre-wrap">{change.answer[0]}</span>
              </div>
              <div className="flex flex-col gap-0.5">
                <span className="text-muted">{t.otherRun}</span>
                <span className="break-words whitespace-pre-wrap">{change.answer[1]}</span>
              </div>
            </div>
          )}
        </div>
      ))}
    </li>
  )
}

/** The result of comparing two recordings: one line when they are the same, else the steps. */
export function RecordingComparisonView({ comparison }: { comparison: RecordingComparison }) {
  const t = useT().runTools.recording
  const different = comparison.steps.filter((step) => !step.same)
  if (comparison.identical) {
    return (
      <p role="status" className="m-0 text-ok-deep">
        {t.identical}
      </p>
    )
  }
  return (
    <div role="status" className="flex flex-col gap-2">
      <span className="font-medium">{t.differentSteps(different.length)}</span>
      <ul className="m-0 flex list-none flex-col gap-2 p-0">
        {comparison.steps.map((step) => (
          <StepRow key={step.step ?? 'outside'} step={step} />
        ))}
      </ul>
    </div>
  )
}
