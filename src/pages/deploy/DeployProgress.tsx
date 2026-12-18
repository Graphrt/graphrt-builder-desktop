import { useState } from 'react'
import type { DeployOutcome, DeployProblem, DeployStep } from '@/api/deployTypes'
import { Badge, Button, Icon, LinkButton, Spinner, StatusDot, joinClassNames } from '@/components/ui'
import { getCredentialStoreName } from '@/lib/platform'
import { agentPath, routePaths } from '@/routes'
import { DevelopersDetails } from './DeployDialog'
import { DeployProblemNotice } from './DeployProblemNotice'
import { NewAccessKey } from './NewAccessKey'
import { CopyButton } from './CopyButton'
import { currentDeployStep, deployProgressPercent, deployStepLabels, deployStepOrder, deployStepViews, describeDeployFailure, failedDeployStep, type StepStates, type StepView } from './deployDisplay'
import { messages } from '@/i18n'

interface DeployProgressViewProps {
  stepStates: StepStates
  logLines: string[]
  /** One plain sentence when it failed; null while running. */
  errorMessage: string | null
  /** The provider's refusal with its fix (Google Cloud), shown instead of `errorMessage`. */
  problem?: DeployProblem | null
  onCancel: () => void
  onRetry: () => void
  isCancelling: boolean
}

const stepMarkerClassNames: Record<StepView, string> = {
  done: 'bg-ok text-inverse',
  failed: 'bg-danger text-inverse',
  running: 'bg-brand-soft text-brand',
  pending: 'bg-chip text-muted',
}

function StepMarker({ view }: { view: StepView }) {
  return (
    <span className={joinClassNames('flex size-7 shrink-0 items-center justify-center rounded-full', stepMarkerClassNames[view])}>
      {view === 'done' ? <Icon name="check" size={14} /> : view === 'failed' ? <Icon name="close" size={14} /> : view === 'running' ? <Spinner className="size-4" /> : <StatusDot tone="paused" />}
    </span>
  )
}

/** The four steps in a column joined by a line, each with its own state in words. */
function DeployTimeline({ views }: { views: Record<DeployStep, StepView> }) {
  const words = messages().deploy
  return (
    <ol aria-label={words.progress} className="m-0 flex list-none flex-col rounded-[14px] border border-line bg-surface p-0">
      {deployStepOrder.map((step, index) => {
        const view = views[step]
        const isLast = index === deployStepOrder.length - 1
        return (
          <li key={step} data-step-state={view} aria-current={view === 'running' ? 'step' : undefined} className={joinClassNames('flex items-center gap-3 px-4 py-3', !isLast && 'border-b border-line')}>
            <StepMarker view={view} />
            <span className={joinClassNames('flex-1', view === 'pending' ? 'text-muted' : 'font-medium text-ink')}>{deployStepLabels[step]}</span>
            <span className={joinClassNames('text-[13px]', view === 'failed' ? 'font-semibold text-danger' : view === 'done' ? 'text-ok-strong' : 'text-muted')}>{words.deployStepStatus[view]}</span>
          </li>
        )
      })}
    </ol>
  )
}

interface DeployFailureCardProps {
  message: string
  problem: DeployProblem | null
  stoppedStep: DeployStep | null
  onRetry: () => void
}

/**
 * "It could not go online" in plain words: what stopped it, a clear Try again, and the
 * exact message with a Copy button under Details for whoever has to fix the server.
 */
function DeployFailureCard({ message, problem, stoppedStep, onRetry }: DeployFailureCardProps) {
  const words = messages().deploy
  const friendly = describeDeployFailure(message)
  const technicalText = problem?.technical && problem.technical !== message ? `${message}\n${problem.technical}` : message
  return (
    <div role="alert" className="flex flex-col gap-4 rounded-[14px] border border-danger-line bg-danger-tint p-5 text-ink">
      <div className="flex items-start gap-3">
        <span className="flex size-8 shrink-0 items-center justify-center rounded-full bg-danger text-inverse">
          <Icon name="alert" size={16} />
        </span>
        <div className="flex min-w-0 flex-1 flex-col gap-1.5">
          <h2 className="m-0 text-[18px] font-semibold tracking-[-0.2px] text-danger-deep">{words.itCouldNotGoOnline}</h2>
          {problem ? <DeployProblemNotice problem={problem} /> : <span className="leading-normal">{friendly ?? message}</span>}
          {stoppedStep && <span className="text-[13px] text-ink-2">{words.deployFailure.stoppedAt(deployStepLabels[stoppedStep])}</span>}
        </div>
      </div>
      <div>
        <Button onClick={onRetry}>{words.tryAgain}</Button>
      </div>
      {(friendly !== null || problem === null) && (
        <details className="rounded-xl border border-danger-line bg-surface px-4 py-3 text-[13px] text-body">
          <summary className="cursor-pointer font-medium text-ink-2">{words.deployFailure.whatHappened}</summary>
          <div className="mt-2 flex flex-col gap-2">
            <span className="text-[12px] text-muted">{words.deployFailure.whatHappenedHint}</span>
            <pre className="m-0 max-h-[160px] overflow-auto rounded-lg bg-subtle p-3 font-mono text-[12px] leading-[1.6] whitespace-pre-wrap text-ink-2">{technicalText}</pre>
            <CopyButton text={technicalText} label={words.deployFailure.copyDetails} copiedLabel={words.deployFailure.copiedDetails} />
          </div>
        </details>
      )}
    </div>
  )
}

/** "Putting it online…": the bar and the timeline while it runs; the failure card when it stopped. Technical log under Details. */
export function DeployProgressView({ stepStates, logLines, errorMessage, problem = null, onCancel, onRetry, isCancelling }: DeployProgressViewProps) {
  const percent = deployProgressPercent(stepStates)
  const currentStep = currentDeployStep(stepStates)
  const views = deployStepViews(stepStates, errorMessage !== null)
  return (
    <section aria-label={messages().deploy.puttingItOnline} className="flex max-w-[880px] flex-col gap-5">
      {errorMessage ? (
        <DeployFailureCard message={errorMessage} problem={problem} stoppedStep={failedDeployStep(stepStates)} onRetry={onRetry} />
      ) : (
        <>
          <div className="flex flex-col gap-1">
            <h2 className="m-0 text-[20px] font-semibold tracking-[-0.2px]">{messages().deploy.puttingItOnline2}</h2>
            <span className="text-body">{deployStepLabels[currentStep]}</span>
          </div>
          <div className="flex items-center gap-3">
            <div role="progressbar" aria-label={messages().deploy.progress} aria-valuemin={0} aria-valuemax={100} aria-valuenow={percent} className="h-2 flex-1 overflow-hidden rounded-full bg-chip">
              <div className="h-full rounded-full bg-brand transition-[width] duration-500" style={{ width: `${percent}%` }} />
            </div>
            <span className="w-10 text-right text-[13px] font-semibold text-ink-2">{percent}%</span>
          </div>
        </>
      )}
      <DeployTimeline views={views} />
      <DevelopersDetails summary={messages().deploy.details}>
        <span className="text-[12px] text-muted">{messages().deploy.technicalLogForDevelopers}</span>
        <pre className="m-0 max-h-[240px] overflow-auto rounded-lg bg-subtle p-3 font-mono text-[12px] leading-[1.6] text-ink-2">{logLines.length > 0 ? logLines.join('\n') : messages().deploy.waitingForTheFirstMessage}</pre>
      </DevelopersDetails>
      {!errorMessage && (
        <div className="flex gap-2">
          <Button variant="secondary" onClick={onCancel} disabled={isCancelling}>
            {isCancelling ? messages().deploy.stopping : messages().deploy.cancel}
          </Button>
        </div>
      )}
    </section>
  )
}

interface DeployDoneViewProps {
  agentId: string
  agentName: string
  outcome: DeployOutcome
}

/**
 * "<agent> is online": what happens now, and the connection details for developers: the key of a
 * first deploy (shown once; later deploys keep the saved one) and "Make a new key".
 */
export function DeployDoneView({ agentId, agentName, outcome }: DeployDoneViewProps) {
  const [isKeyShown, setIsKeyShown] = useState(false)
  const [copied, setCopied] = useState(false)
  const url = outcome.view.deployment.url ?? ''
  // graphrt names the workflow after the agent file the desktop sends (`agent.yaml`).
  const runsEndpoint = `${url}/v1/workflows/${outcome.workflow ?? 'agent'}/runs`
  const curlExample = messages().deploy.curlXPostRunsendpointHAuthorization(runsEndpoint)
  return (
    <section aria-label={messages().deploy.itIsOnline} className="flex max-w-[720px] flex-col gap-5">
      <div className="flex flex-col gap-2">
        <h2 className="m-0 text-[22px] font-semibold tracking-[-0.3px]">{agentName} {messages().deploy.isOnline}</h2>
        <Badge tone="ok" className="w-fit">
          <StatusDot tone="ok" /> {messages().deploy.onlineWorking}
        </Badge>
        <span className="leading-normal text-body">{messages().deploy.itKeepsWorkingWhenYourComputer}</span>
        {outcome.memoryKept === true && <span className="leading-normal text-body">{messages().abilities.online.remembersOnline}</span>}
        {outcome.memoryUnconfirmed && (
          <span role="note" className="rounded-[10px] border border-amber-line-2 bg-amber-tint px-3 py-2 text-[13px] leading-normal text-amber-deep">
            {messages().abilities.online.memoryUnconfirmed}
          </span>
        )}
        {outcome.telegramWebhookError !== null && outcome.telegramWebhookError !== undefined && (
          <span role="note" className="rounded-[10px] border border-amber-line-2 bg-amber-tint px-3 py-2 text-[13px] leading-normal text-amber-deep">
            {messages().abilities.online.telegramNotConnected(outcome.telegramWebhookError)}
          </span>
        )}
        {outcome.memoryKept === false && (
          <span role="note" className="rounded-[10px] border border-amber-line-2 bg-amber-tint px-3 py-2 text-[13px] leading-normal text-amber-deep">
            {messages().abilities.online.forgetsOnline}
          </span>
        )}
      </div>
      <div className="flex flex-wrap gap-2">
        <LinkButton to={`${routePaths.runs}?where=online`}>{messages().deploy.openRuns}</LinkButton>
        <LinkButton to={agentPath('builder', agentId)} variant="secondary">
          {messages().deploy.backToTheAgent}
        </LinkButton>
      </div>
      <DevelopersDetails summary={messages().deploy.connectionDetailsForDevelopers}>
        <span className="font-medium text-ink-2">{messages().deploy.webAddress}</span>
        <code className="break-all rounded-lg bg-subtle px-3 py-2 font-mono text-[12px]">{runsEndpoint}</code>
        <span className="font-medium text-ink-2">{messages().deploy.accessKey}</span>
        {outcome.apiKey ? (
          <>
            <code className="break-all rounded-lg bg-subtle px-3 py-2 font-mono text-[12px]">{isKeyShown ? outcome.apiKey : 'grk_••••••••••••••••'}</code>
            <span className="flex flex-wrap gap-2">
              {!isKeyShown && (
                <Button size="sm" variant="secondary" onClick={() => setIsKeyShown(true)}>
                  {messages().deploy.showAccessKeyOnce}
                </Button>
              )}
              <Button
                size="sm"
                variant="ghost"
                onClick={() => {
                  void navigator.clipboard?.writeText(curlExample)
                  setCopied(true)
                }}
              >
                {copied ? messages().deploy.copied : messages().deploy.copyExample}
              </Button>
            </span>
            <span className="text-[12px] text-muted">{messages().deploy.afterYouLeaveThisPageThe}{' '}{getCredentialStoreName()}{messages().deploy.forRuns}</span>
          </>
        ) : (
          <span>{outcome.view.hasApiKey ? messages().deploy.theSameKeyAsBeforeKept(getCredentialStoreName()) : messages().deploy.noKeyIsSavedOnThis}</span>
        )}
        <NewAccessKey agentId={agentId} />
      </DevelopersDetails>
    </section>
  )
}
