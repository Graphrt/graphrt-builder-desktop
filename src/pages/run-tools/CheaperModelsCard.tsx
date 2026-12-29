import { useState } from 'react'
import { applyModelChanges, getSavingsPlan, tryCheaperModels } from '@/api/cost'
import type { ModelTrial, SavingsAdvice, SavingsPlan, StepAdvice } from '@/api/costTypes'
import type { RunRecording } from '@/api/recordingTypes'
import { ConfirmChangeDialog } from '@/components/ConfirmChangeDialog'
import { Button } from '@/components/ui'
import { toError } from '@/lib/errors'
import { getProviderName } from '@/lib/agentDisplay'
import { localCliShortNames } from '@/lib/settings'
import type { LocalCliProvider } from '@/api/types'
import { formatRupiah } from '@/lib/rupiah'
import { useT } from '@/i18n'

interface CheaperModelsCardProps {
  runId: string
  agentId: string
  recording: RunRecording
}

const cardClassNames = 'flex flex-col gap-3 rounded-xl border border-line bg-surface p-4'

/**
 * Who gets the instructions of the run in the test. An AI command line tool runs here but sends them to its own
 * AI service, so it is named with that service, not as "on this computer".
 */
export function receiverName(provider: string, cliReceiver: (tool: string) => string): string {
  const tool = localCliShortNames[provider as LocalCliProvider] as string | undefined
  return tool ? cliReceiver(tool) : getProviderName(provider)
}

/** The models the plan would try. */
export function selectedModels(plan: SavingsPlan): string[] {
  return plan.candidates.filter((candidate) => candidate.selected).map((candidate) => candidate.model)
}

function PlanView({ plan, onTry, isTrying }: { plan: SavingsPlan; onTry: () => void; isTrying: boolean }) {
  const t = useT().runTools.cost
  const models = selectedModels(plan)
  return (
    <div className="flex flex-col gap-2">
      <p className="m-0 text-body">{t.planRun(formatRupiah(plan.runCost.expected), plan.modelCalls)}</p>
      <ul className="m-0 flex list-none flex-col gap-1 p-0">
        {plan.candidates.map((candidate) => (
          <li key={candidate.model} className={candidate.selected ? '' : 'text-muted'}>
            {candidate.selected ? t.candidateLine(candidate.model, formatRupiah(candidate.savesPerRun)) : `${candidate.model}. ${t.candidateSkipped(candidate.skipped ?? '')}`}
          </li>
        ))}
      </ul>
      {models.length === 0 ? (
        <p className="m-0 text-body">{t.nothingToTry}</p>
      ) : (
        <>
          <p className="m-0 text-body">{t.testCost(formatRupiah(plan.testCost.expected), formatRupiah(plan.testCost.high))}</p>
          <div>
            <Button variant="primary" onClick={onTry} disabled={isTrying}>
              {t.tryIt}
            </Button>
          </div>
        </>
      )}
    </div>
  )
}

function AdviceRow({ step, onUse }: { step: StepAdvice; onUse: (step: StepAdvice) => void }) {
  const t = useT().runTools.cost
  return (
    <li className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-line bg-canvas p-3">
      <div className="flex min-w-0 flex-col gap-0.5">
        <span className="font-medium">{step.switch && step.toModel ? t.stepMove(step.step, step.fromModel, step.toModel) : t.stepKeep(step.step, step.fromModel)}</span>
        {step.switch && <span className="text-[13px] text-ok-deep">{t.saves(formatRupiah(step.savesPerRun))}</span>}
      </div>
      {step.switch && (
        <Button variant="secondary" size="sm" onClick={() => onUse(step)}>
          {t.useModel}
        </Button>
      )}
    </li>
  )
}

type CostTexts = ReturnType<typeof useT>['runTools']['cost']

/** How far the test of one model came, in plain sentences: where it stopped, that no step sent or saved anything, and whether its answers are compared. */
export function trialLine(trial: ModelTrial, t: CostTexts): string {
  const at = t.atStep(trial.step)
  // A message often ends with its own full stop: it goes in brackets without one.
  const message = (trial.message ?? '').trim().replace(/\.+$/, '')
  if (trial.outcome === 'couldNotStart') return `${t.couldNotStart(trial.model, message)} ${t.nothingOut}`
  if (trial.outcome === 'stoppedBeforeEnd') return `${t.stoppedBeforeEnd(trial.model, message)} ${t.nothingOut}`
  if (trial.outcome === 'failed') {
    const failed = t.modelFailed(trial.model, trial.step ?? '', message)
    return [failed, trial.unlikeRecordedRun ? t.failedUnlikeRecorded : t.failedNotCompared, t.nothingOut].join(' ')
  }
  const first = {
    finished: () => t.modelFinished(trial.model),
    stoppedAtStep: () => (trial.answered ? `${t.modelStopped(trial.model, at)} ${t.modelStoppedAfterAnswers}` : t.modelStopped(trial.model, at)),
    approval: () => t.modelApproval(trial.model, at),
    helperAgent: () => t.modelHelper(trial.model, at),
    otherModel: () => t.modelOtherModel(trial.model, at),
    memoryWrite: () => t.modelMemory(trial.model, at),
  }[trial.outcome]()
  const compared = trial.compared ? (trial.outcome === 'finished' ? null : t.partlyCompared) : t.notCompared
  return [first, t.nothingOut, compared].filter(Boolean).join(' ')
}

function AdviceView({ advice, agentId }: { advice: SavingsAdvice; agentId: string }) {
  const t = useT().runTools.cost
  const [chosen, setChosen] = useState<StepAdvice | null>(null)
  const [isApplying, setIsApplying] = useState(false)
  const [message, setMessage] = useState<{ ok: boolean; text: string } | null>(null)

  const apply = async (step: StepAdvice) => {
    if (!step.toModel) return
    setIsApplying(true)
    try {
      await applyModelChanges(agentId, [{ step: step.step, provider: advice.provider, model: step.toModel }])
      setMessage({ ok: true, text: t.applied })
      setChosen(null)
    } catch (applyError) {
      setMessage({ ok: false, text: t.couldNotApply(toError(applyError).message) })
      setChosen(null)
    } finally {
      setIsApplying(false)
    }
  }

  return (
    <div className="flex flex-col gap-2">
      <h4 className="m-0 text-[14px] font-semibold">{t.adviceHeading}</h4>
      <ul className="m-0 flex list-none flex-col gap-1 p-0 text-[13px] text-body">
        {advice.models.map((trial) => (
          <li key={trial.model}>{trialLine(trial, t)}</li>
        ))}
      </ul>
      <ul className="m-0 flex list-none flex-col gap-2 p-0">
        {advice.steps.map((step) => (
          <AdviceRow key={step.step} step={step} onUse={setChosen} />
        ))}
      </ul>
      {advice.savesPerRun > 0 && <p className="m-0 font-medium">{t.totalSaves(formatRupiah(advice.savesPerRun))}</p>}
      {advice.steps.length > 0 && <p className="m-0 text-[13px] text-muted">{t.caveat}</p>}
      {message && (
        <p role={message.ok ? 'status' : 'alert'} className={`m-0 text-[13px] ${message.ok ? 'text-ok-deep' : 'text-danger'}`}>
          {message.text}
        </p>
      )}
      {chosen?.toModel && (
        <ConfirmChangeDialog title={t.applyTitle} confirmLabel={t.applyButton} cancelLabel={t.cancel} onConfirm={() => void apply(chosen)} onCancel={() => setChosen(null)} isBusy={isApplying}>
          <p className="m-0">{t.applyBody(chosen.step, chosen.fromModel, chosen.toModel)}</p>
        </ConfirmChangeDialog>
      )}
    </div>
  )
}

/**
 * "Could a cheaper AI model do the same job?" for a run that worked and was recorded. Step 1 shows
 * which models are worth trying and what trying costs (nothing is spent yet, and only model names
 * and the size of each call are sent, as the card says). Step 2 asks every time, saying what is
 * sent and to whom, and only after "I agree" plays the run on them. Step 3 offers a button per step
 * to move it, which changes the agent after one more confirmation.
 */
export function CheaperModelsCard({ runId, agentId, recording }: CheaperModelsCardProps) {
  const t = useT().runTools.cost
  const [plan, setPlan] = useState<SavingsPlan | null>(null)
  const [advice, setAdvice] = useState<SavingsAdvice | null>(null)
  const [state, setState] = useState<'idle' | 'planning' | 'confirming' | 'trying'>('idle')
  const [error, setError] = useState<{ during: 'plan' | 'try'; error: Error } | null>(null)

  if (recording.modelCalls === 0) return null

  const look = async () => {
    setState('planning')
    setError(null)
    try {
      setPlan(await getSavingsPlan(runId))
    } catch (planError) {
      setError({ during: 'plan', error: toError(planError) })
    } finally {
      setState('idle')
    }
  }

  const tryThem = async () => {
    if (!plan) return
    setState('trying')
    setError(null)
    try {
      setAdvice(await tryCheaperModels(runId, selectedModels(plan), true))
    } catch (tryError) {
      setError({ during: 'try', error: toError(tryError) })
    } finally {
      setState('idle')
    }
  }

  return (
    <section aria-labelledby={`cheaper-${runId}`} className={cardClassNames}>
      <h3 id={`cheaper-${runId}`} className="m-0 text-[15px] font-semibold">
        {t.savingsHeading}
      </h3>
      {!plan && (
        <>
          <p className="m-0 leading-normal text-body">{t.savingsIntro}</p>
          <div>
            <Button variant="secondary" onClick={() => void look()} disabled={state === 'planning'}>
              {state === 'planning' ? t.checking : t.check}
            </Button>
          </div>
        </>
      )}
      {/* With nothing compared (every model stopped or failed) the plan stays, to try again. */}
      {plan && (!advice || advice.tried.length === 0) && <PlanView plan={plan} onTry={() => setState('confirming')} isTrying={state === 'trying'} />}
      {state === 'trying' && <span role="status" className="text-[13px] text-body">{t.trying}</span>}
      {advice && <AdviceView advice={advice} agentId={agentId} />}
      {error && (
        <p role="alert" className="m-0 text-[13px] text-danger">
          {error.during === 'plan' ? t.couldNotPlan(error.error.message) : t.couldNotTry(error.error.message)}
        </p>
      )}
      {state === 'confirming' && plan && (
        <ConfirmChangeDialog
          title={t.confirmTitle}
          confirmLabel={t.confirmButton}
          cancelLabel={t.cancel}
          onConfirm={() => void tryThem()}
          onCancel={() => setState('idle')}
        >
          <p className="m-0">{t.confirmBody(selectedModels(plan).join(', '), receiverName(plan.provider, t.cliReceiver), formatRupiah(plan.testCost.high))}</p>
          <p className="m-0">{t.confirmOnlyModels}</p>
          <p className="m-0">{t.confirmSends}</p>
          <p className="m-0">{t.confirmNotSent}</p>
        </ConfirmChangeDialog>
      )}
    </section>
  )
}
