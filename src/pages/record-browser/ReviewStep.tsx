import { useId } from 'react'
import type { Draft } from '@/api/browserRecorderTypes'
import { Badge, Button, Icon, Spinner, joinClassNames } from '@/components/ui'
import { useT } from '@/i18n'
import { Notice } from './Notice'
import { hintClassNames, inputClassNames, labelClassNames } from './fieldStyles'
import { describeReviewStep } from './stepText'

/** What the person chose so far in the review. */
export interface ReviewChoices {
  name: string
  removed: ReadonlySet<string>
  secrets: ReadonlySet<string>
  allowSites: boolean
}

/** Step 3: drop steps, keep a value out of the agent, name it, save. */
export function ReviewStep({
  draft,
  choices,
  saving,
  failure,
  onChange,
  onSave,
  onRecordAgain,
}: {
  draft: Draft
  choices: ReviewChoices
  saving: boolean
  failure: string | null
  onChange: (choices: ReviewChoices) => void
  onSave: () => void
  onRecordAgain: () => void
}) {
  const t = useT().browserRecorder
  const nameId = useId()
  const toggle = (set: ReadonlySet<string>, id: string): Set<string> => {
    const next = new Set(set)
    if (!next.delete(id)) next.add(id)
    return next
  }
  const remaining = draft.review.steps.filter((step) => !choices.removed.has(step.id)).length
  return (
    <section className="flex flex-col gap-5" aria-labelledby="review-title">
      <header className="flex flex-col gap-1">
        <h2 id="review-title" className="m-0 text-[20px] font-semibold tracking-[-0.2px]">
          {t.reviewTitle}
        </h2>
        <p className="m-0 max-w-[70ch] leading-normal text-body">{t.reviewIntro}</p>
      </header>
      {draft.warnings.length > 0 && (
        <Notice tone="warn">
          <strong className="block">{t.warningsTitle}</strong>
          <ul className="mt-1 mb-0 flex flex-col gap-0.5 pl-4">
            {draft.warnings.map((warning) => (
              <li key={warning}>{warning}</li>
            ))}
          </ul>
        </Notice>
      )}
      <div className="flex flex-col gap-2">
        <h3 className="m-0 text-[15px] font-semibold">{t.stepsTitle}</h3>
        {draft.review.steps.length === 0 && <p className="m-0 text-body">{t.noStepsRecorded}</p>}
        <ol className="m-0 flex list-none flex-col gap-1.5 p-0">
          {draft.review.steps.map((step) => {
            const removed = choices.removed.has(step.id)
            return (
              <li key={step.id} className="flex flex-wrap items-center gap-2 rounded-[10px] border border-line bg-surface px-3 py-2">
                <span className={joinClassNames('min-w-0 flex-1 break-words text-[14px]', removed ? 'text-muted line-through' : 'text-ink')}>{describeReviewStep(t, step)}</span>
                {draft.pausedSteps.includes(step.id) && <Badge tone="amber">{t.pausedBadge}</Badge>}
                {step.fragile && !removed && <Badge tone="amber">{t.fragile}</Badge>}
                {removed && <Badge>{t.stepRemoved}</Badge>}
                <Button size="sm" variant="ghost" onClick={() => onChange({ ...choices, removed: toggle(choices.removed, step.id) })} disabled={saving}>
                  <Icon name={removed ? 'play' : 'trash'} size={14} />
                  {removed ? t.keepStep : t.removeStep}
                </Button>
              </li>
            )
          })}
        </ol>
      </div>
      {draft.review.inputs.length > 0 && (
        <div className="flex flex-col gap-2">
          <h3 className="m-0 text-[15px] font-semibold">{t.inputsTitle}</h3>
          <p className={`m-0 ${hintClassNames}`}>{t.inputsHint}</p>
          <ul className="m-0 flex list-none flex-col gap-1.5 p-0">
            {draft.review.inputs.map((input) => {
              const secret = input.secret || choices.secrets.has(input.name)
              return (
                <li key={input.name} className="flex flex-wrap items-center gap-2 rounded-[10px] border border-line bg-surface px-3 py-2">
                  <span className="min-w-0 flex-1 text-[14px] text-ink">
                    <span className="font-medium">{input.label || input.name}</span>
                    <span className="ml-2 break-all text-body">{secret ? t.secretValue : t.recordedValue(input.default ?? '')}</span>
                  </span>
                  <label className="flex cursor-pointer items-center gap-1.5 text-[13px] text-ink-2">
                    <input
                      type="checkbox"
                      checked={secret}
                      disabled={saving || input.secret}
                      onChange={() => onChange({ ...choices, secrets: toggle(choices.secrets, input.name) })}
                    />
                    {t.askEveryTime}
                  </label>
                </li>
              )
            })}
          </ul>
        </div>
      )}
      <label htmlFor={nameId} className={labelClassNames}>
        {t.agentNameLabel}
        <input id={nameId} className={inputClassNames} value={choices.name} maxLength={60} onChange={(event) => onChange({ ...choices, name: event.target.value })} disabled={saving} />
      </label>
      <label className="flex cursor-pointer items-start gap-2 text-[14px] text-ink">
        <input className="mt-1" type="checkbox" checked={choices.allowSites} onChange={(event) => onChange({ ...choices, allowSites: event.target.checked })} disabled={saving} />
        <span className="flex flex-col gap-0.5">
          {t.allowSites(draft.domains.join(', '))}
          <span className={hintClassNames}>{t.allowSitesHint}</span>
        </span>
      </label>
      {failure && <Notice tone="error">{failure}</Notice>}
      <div className="flex flex-wrap items-center gap-2">
        <Button onClick={onSave} disabled={saving || remaining === 0 || choices.name.trim() === ''}>
          {saving ? <Spinner /> : <Icon name="check" size={16} />}
          {saving ? t.saving : t.save}
        </Button>
        <Button variant="ghost" onClick={onRecordAgain} disabled={saving}>
          {t.recordAgain}
        </Button>
      </div>
    </section>
  )
}
