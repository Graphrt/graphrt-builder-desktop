import { useCallback, useEffect, useId, useState, type ReactNode } from 'react'
import { useNavigate, useParams, useSearchParams } from 'react-router-dom'
import { isBackendErrorWithCode } from '@/api/client'
import { checkDeployCompatibility, getAgentDeployment, getDeployReview } from '@/api/deploy'
import { noOnlineFeatures, type CompatibilityReport, type DeployOutcome, type DeployReview } from '@/api/deployTypes'
import type { FlowInput } from '@/api/types'
import { getStudioPublishInfo, type StudioPublishInfo } from '@/api/studioPublish'
import { AppShell, PageFrame, PageTitleBlock } from '@/components/layout'
import { Button, Icon, LinkButton } from '@/components/ui'
import { useAgent } from '@/hooks/useAgent'
import { useFlowSummary } from '@/hooks/useFlowSummary'
import { useT } from '@/i18n'
import { agentPath, routePaths, sampleAgentId } from '@/routes'
import { awsRegionLabel } from '@/pages/deploy/aws'
import { CompatibilityChecklist } from '@/pages/deploy/CompatibilityChecklist'
import { DevelopersDetails } from '@/pages/deploy/DeployDialog'
import { CopyButton } from '@/pages/deploy/CopyButton'
import { plainErrorMessage } from '@/pages/deploy/deployDisplay'
import { DeployProgressView } from '@/pages/deploy/DeployProgress'
import { memoryRefused } from '@/pages/deploy/ReviewStep'
import { useDeployRun } from '@/pages/deploy/useDeployRun'
import { WizardStepper } from '@/pages/deploy/WizardStepper'
import { DeployReleaseNotice } from '@/pages/quality/DeployReleaseNotice'

/** The wizard's screens: the stepper shows Check, Name and access, Done. */
export type StudioPublishScreen = 'check' | 'access' | 'publishing' | 'done'

const stepIndex: Record<StudioPublishScreen, number> = { check: 0, access: 1, publishing: 2, done: 2 }

/** What the wizard reads before its first card. */
interface PublishContext {
  info: StudioPublishInfo
  report: CompatibilityReport
  /** The keys and abilities that go along; null when the server could not say (the card is left out). */
  review: DeployReview | null
  isUpdate: boolean
}

/**
 * The tidy address of a published agent, `https://<team>.studio.graphrt.com/api/<name>`, or null when
 * this page is not served from a team's Studio address (then the Function URL is the address). `<name>`
 * is the deployment name without the team: the front Worker looks the agent up as `<team>-<name>`, or
 * `<team>--<name>` for a tenant of a shared cell (a team's own Studio names it with one dash).
 *
 * @example
 * studioApiAddressOf('https://insignia.studio.graphrt.com', 'insignia', 'insignia-menu-bot') // 'https://insignia.studio.graphrt.com/api/menu-bot'
 * studioApiAddressOf('http://localhost:5173', 'insignia', 'insignia-menu-bot') // null
 */
export function studioApiAddressOf(origin: string, team: string, deploymentName: string): string | null {
  const match = /^https:\/\/([a-z0-9-]+)\.studio\.graphrt\.com$/.exec(origin)
  const name = deploymentName.startsWith(`${team}--`) ? deploymentName.slice(team.length + 2) : deploymentName.startsWith(`${team}-`) ? deploymentName.slice(team.length + 1) : ''
  if (!match || match[1] !== team || !/^[a-z0-9][a-z0-9-]*$/.test(name)) return null
  return `${origin}/api/${name}`
}

/** `POST <url>/v1/workflows/<workflow>/runs`: what an app calls (`url` is the tidy address when there is one). */
export function runsEndpointOf(outcome: DeployOutcome, tidyAddress: string | null = null): string {
  const url = (tidyAddress ?? outcome.view.deployment.url ?? '').replace(/\/+$/, '')
  // graphrt names the workflow after the agent file the builder sends (`agent.yaml`).
  return `${url}/v1/workflows/${outcome.workflow ?? 'agent'}/runs`
}

/** A value to put in the example call for one input: its default, else something of its type. */
function exampleValueOf(input: FlowInput): unknown {
  if (input.defaultValue !== undefined && input.defaultValue !== null) return input.defaultValue
  switch (input.inputType) {
    case 'number':
      return 1
    case 'checkbox':
      return true
    case 'select':
      return input.options?.[0] ?? ''
    case 'json':
      return {}
    default:
      return input.label || input.name
  }
}

/**
 * The `inputs` of an example call: every input of the agent by name, so the call works as it is
 * (the person replaces the values).
 *
 * @example
 * exampleInputsOf([{ name: 'question', label: 'Question', required: true }]) // { question: 'Question' }
 */
export function exampleInputsOf(inputs: readonly FlowInput[]): Record<string, unknown> {
  return Object.fromEntries(inputs.map((input) => [input.name, exampleValueOf(input)]))
}

/**
 * A ready-to-run `curl` of the published API: with the key when it is shown (once), with
 * `$GRAPHRT_API_KEY` otherwise, and the agent's inputs in the body.
 *
 * @example
 * curlExampleOf('https://x.on.aws/v1/workflows/agent/runs', null, { question: 'Hi' }) // 'curl -X POST https://x… -H "Authorization: Bearer $GRAPHRT_API_KEY" … -d '{"inputs":{"question":"Hi"}}''
 */
export function curlExampleOf(runsEndpoint: string, apiKey: string | null, inputs: Record<string, unknown> = {}): string {
  const authorization = `Bearer ${apiKey ?? '$GRAPHRT_API_KEY'}`
  // Single quotes around the body: a quote inside it ends the shell string, so it is spelled '\''.
  const body = JSON.stringify({ inputs }).replace(/'/g, `'\\''`)
  return [`curl -X POST ${runsEndpoint} \\`, `  -H "Authorization: ${authorization}" \\`, `  -H "Content-Type: application/json" \\`, `  -d '${body}'`].join('\n')
}

function Card({ title, children }: { title: string; children: ReactNode }) {
  const headingId = useId()
  return (
    <section aria-labelledby={headingId} className="flex flex-col gap-2 rounded-[14px] border border-line bg-surface p-4">
      <h3 id={headingId} className="m-0 text-[14px] font-semibold">
        {title}
      </h3>
      {children}
    </section>
  )
}

/** A value in a box that scrolls sideways instead of wrapping, with Copy on its right (below it when `block`). */
function CopyableValue({ label, value, note, block = false }: { label?: string; value: string; note?: string; block?: boolean }) {
  const t = useT().studio.publish
  const copy = <CopyButton text={value} label={t.copy} copiedLabel={t.copied} />
  return (
    <div className="flex flex-col gap-1.5">
      {label && <span className="text-[12px] font-medium text-muted">{label}</span>}
      {block ? (
        <>
          <pre className="m-0 overflow-x-auto rounded-lg bg-subtle px-3 py-2 font-mono text-[12px] leading-[1.6] whitespace-pre">{value}</pre>
          {copy}
        </>
      ) : (
        <div className="flex items-center gap-2">
          <code className="min-w-0 flex-1 overflow-x-auto rounded-lg bg-subtle px-3 py-2 font-mono text-[13px] whitespace-nowrap">{value}</code>
          {copy}
        </div>
      )}
      {note && <span className="text-[12px] leading-normal text-muted">{note}</span>}
    </div>
  )
}

interface AccessStepProps {
  context: PublishContext
  onPublish: () => void
  onBack: () => void
}

/** Card 2, "Name and access": the API's name, who can call it, where it runs, its limits and the keys it takes along. */
function AccessStep({ context, onPublish, onBack }: AccessStepProps) {
  const words = useT()
  const t = words.studio.publish
  const { info, review, isUpdate } = context
  const blockedReason = !info.canPublish ? t.cannotPublish : !info.roleConfigured ? t.notSetUp : review && memoryRefused(review.goesWith) ? words.abilities.online.memoryRefusedReason : null
  const minutes = Math.max(1, Math.round(info.maxRequestSeconds / 60))
  return (
    <section aria-label={t.accessTitle} className="flex flex-col gap-4">
      <h2 className="m-0 text-[20px] font-semibold tracking-[-0.2px]">{t.accessTitle}</h2>
      <div className="grid grid-cols-[repeat(auto-fit,minmax(min(100%,320px),1fr))] gap-3">
        <Card title={t.nameLabel}>
          <span className="font-mono text-[13px] break-all">{info.deploymentName ?? '…'}</span>
        </Card>
        <Card title={t.whoCanCall}>
          <span className="text-[13px] leading-normal text-body">{t.whoCanCallDetail}</span>
        </Card>
        <Card title={t.whereItRuns}>
          <span className="text-[13px] leading-normal text-body">{t.whereItRunsDetail(awsRegionLabel(info.region))}</span>
        </Card>
        <Card title={t.limits}>
          <ul className="m-0 flex list-disc flex-col gap-1 pl-5 text-[13px] leading-normal text-body">
            <li>{t.maxRequest(minutes)}</li>
            {info.runsKept !== null && <li>{t.runsKept(info.runsKept)}</li>}
            <li>{t.noChatApps}</li>
          </ul>
        </Card>
        {review && (
          <Card title={t.keysCopied}>
            {review.keys.length === 0 ? (
              <span className="text-[13px] text-body">{t.noKeys}</span>
            ) : (
              <ul className="m-0 flex list-none flex-col gap-1.5 p-0">
                {review.keys.map((key) => (
                  <li key={key.envName} className="flex items-start gap-2">
                    <Icon name="check" size={15} className="mt-0.5 shrink-0 text-ok" />
                    <span className="text-[13px]">{key.friendlyName}</span>
                  </li>
                ))}
              </ul>
            )}
            <span className="text-[12px] text-muted">{t.keysCopiedDetail}</span>
          </Card>
        )}
      </div>
      {blockedReason && (
        <p role="status" className="m-0 rounded-[12px] border border-line bg-subtle px-4 py-3 text-[13px] leading-normal text-ink-2">
          {blockedReason}
        </p>
      )}
      <div className="flex flex-wrap gap-2">
        {info.canPublish && (
          <Button onClick={onPublish} disabled={blockedReason !== null}>
            {isUpdate ? t.updateButton : t.publishButton}
          </Button>
        )}
        <Button variant="ghost" onClick={onBack}>
          {t.back}
        </Button>
      </div>
      <DevelopersDetails>
        <span>
          AWS Lambda <code>{info.functionName ?? '…'}</code> · <code>{info.region}</code>
        </span>
      </DevelopersDetails>
    </section>
  )
}

/** Card 3, "Done": the address, the key (once) and a `curl` to try it. */
function DoneStep({ agentId, agentName, team, outcome }: { agentId: string; agentName: string; team: string; outcome: DeployOutcome }) {
  const t = useT().studio.publish
  const tidyAddress = studioApiAddressOf(window.location.origin, team, outcome.view.deployment.deploymentName)
  const functionUrl = (outcome.view.deployment.url ?? '').replace(/\/+$/, '')
  const runsEndpoint = runsEndpointOf(outcome, tidyAddress)
  const { data: flow } = useFlowSummary(agentId)
  return (
    <section aria-label={t.steps.done} className="flex max-w-[880px] flex-col gap-5">
      <div className="flex items-start gap-3 rounded-[14px] border border-ok-soft bg-ok-tint p-5">
        <span className="flex size-9 shrink-0 items-center justify-center rounded-full bg-ok text-inverse">
          <Icon name="check" size={18} />
        </span>
        <div className="flex flex-col gap-1.5">
          <h2 className="m-0 text-[20px] font-semibold tracking-[-0.3px] text-ink">{t.doneTitle(agentName)}</h2>
          <span className="leading-normal text-body">{t.doneBody}</span>
        </div>
      </div>
      <Card title={t.address}>
        <CopyableValue label="POST" value={runsEndpoint} />
        {tidyAddress && functionUrl && <CopyableValue label={t.directAddress} value={`${functionUrl}/v1/workflows/${outcome.workflow ?? 'agent'}/runs`} />}
      </Card>
      <Card title={t.apiKey}>
        {outcome.apiKey ? <CopyableValue value={outcome.apiKey} note={t.apiKeyOnce} /> : <span className="text-[13px] text-body">{t.apiKeySame}</span>}
      </Card>
      <Card title={t.example}>
        <CopyableValue label="curl" block value={curlExampleOf(runsEndpoint, outcome.apiKey, exampleInputsOf(flow?.inputs ?? []))} />
      </Card>
      <div className="flex flex-wrap gap-2">
        <LinkButton to={`${routePaths.runs}?where=online`}>{t.openRuns}</LinkButton>
        <LinkButton to={agentPath('builder', agentId)} variant="secondary">
          {t.backToAgent}
        </LinkButton>
      </div>
    </section>
  )
}

/**
 * Publish as API in Graphrt Studio (the Put it online route on the web host): Check (the
 * compatibility checklist), Name and access, then progress and Done with the address, the API
 * key shown once and a `curl` example. Always AWS Lambda in the team's region; the server picks
 * the name and the role. `?screen=review` opens Name and access directly (an update).
 */
export function StudioPublishPage() {
  const agentId = useParams().agentId ?? sampleAgentId
  const [searchParams] = useSearchParams()
  const navigate = useNavigate()
  const t = useT().studio.publish
  const agentState = useAgent(agentId)
  const agentName = agentState.data?.name ?? ''
  const [context, setContext] = useState<PublishContext | null>(null)
  const [screen, setScreen] = useState<StudioPublishScreen>(searchParams.get('screen') === 'review' ? 'access' : 'check')
  const [loadError, setLoadError] = useState<string | null>(null)
  const [needsRelease, setNeedsRelease] = useState(false)
  const deployRun = useDeployRun(agentId)

  const showError = useCallback((error: unknown) => {
    if (isBackendErrorWithCode(error, 'needs_release')) setNeedsRelease(true)
    else setLoadError(plainErrorMessage(error))
  }, [])

  const load = useCallback(async () => {
    setLoadError(null)
    try {
      const [info, report, view] = await Promise.all([getStudioPublishInfo(agentId), checkDeployCompatibility(agentId), getAgentDeployment(agentId)])
      // The keys card is extra: the wizard works without it.
      const review = await getDeployReview(agentId, 'aws').catch(() => null)
      setContext({ info, report, review, isUpdate: view !== null && view.deployment.status !== 'failed' })
    } catch (error) {
      showError(error)
    }
  }, [agentId, showError])

  useEffect(() => {
    void load()
  }, [load])

  async function publish() {
    if (!context) return
    setScreen('publishing')
    const { review, info } = context
    const succeeded = await deployRun.start('aws', {
      mode: 'scale_to_zero',
      area: 'asia',
      image: null,
      // An update keeps the chat page and the rest as they were; a first publish starts with none.
      features: review?.features ?? noOnlineFeatures,
      cloudPlace: null,
      // The server publishes in its own region whatever is sent; sent for the record.
      region: info.region,
    })
    if (succeeded) setScreen('done')
  }

  const backToAgent = () => navigate(agentPath('builder', agentId))
  const title = context?.isUpdate ? t.update : t.title

  return (
    <AppShell agents={{ kind: 'list', activeAgentId: agentId }}>
      <PageFrame ariaLabel={title} className="gap-5">
        <PageTitleBlock title={title} subtitle={agentName} />
        <WizardStepper labels={[t.steps.check, t.steps.access, t.steps.done]} activeIndex={stepIndex[screen]} isFailed={screen === 'publishing' && deployRun.errorMessage !== null} />
        {screen !== 'publishing' && screen !== 'done' && <DeployReleaseNotice agentId={agentId} needsRelease={needsRelease} />}
        {loadError && (
          <p role="alert" className="m-0 rounded-[12px] border border-danger-line bg-danger-tint px-4 py-3 text-danger-deep">
            {loadError}
          </p>
        )}
        {!context && !loadError && !needsRelease && <p className="m-0 text-muted">{t.loading}</p>}
        {context && screen === 'check' && (
          <CompatibilityChecklist
            agentId={agentId}
            agentName={agentName}
            report={context.report}
            readyTitle={t.readyToPublish}
            keepLocalLabel={t.notNow}
            onRecheck={async () => {
              await Promise.all([load(), agentState.reload()])
            }}
            onContinue={() => setScreen('access')}
            onKeepLocal={backToAgent}
          />
        )}
        {context && screen === 'access' && <AccessStep context={context} onPublish={() => void publish()} onBack={() => (searchParams.get('screen') === 'review' ? backToAgent() : setScreen('check'))} />}
        {screen === 'publishing' && (
          <DeployProgressView
            stepStates={deployRun.stepStates}
            logLines={deployRun.logLines}
            errorMessage={deployRun.errorMessage}
            problem={deployRun.problem}
            isCancelling={deployRun.isCancelling}
            onCancel={() => void deployRun.cancel()}
            onRetry={() => void publish()}
          />
        )}
        {screen === 'done' && deployRun.outcome && context && <DoneStep agentId={agentId} agentName={agentName} team={context.info.team} outcome={deployRun.outcome} />}
      </PageFrame>
    </AppShell>
  )
}
