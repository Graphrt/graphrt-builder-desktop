import { useCallback, useEffect, useId, useState, type ReactNode } from 'react'
import { useNavigate, useParams, useSearchParams } from 'react-router-dom'
import { isBackendErrorWithCode } from '@/api/client'
import { checkDeployCompatibility, getAgentDeployment, getDeployReview } from '@/api/deploy'
import { noOnlineFeatures, type CloudPlace, type CompatibilityReport, type DeployOutcome, type DeployProvider, type DeployReview, type DeploymentView, type OnlineFeatures } from '@/api/deployTypes'
import type { FlowInput } from '@/api/types'
import { getOnlineChatApps, getStudioPublishInfo, type AlwaysOnTarget, type ChatAppsStatus, type StudioPlace, type StudioPublishInfo } from '@/api/studioPublish'
import { AppShell, PageFrame, PageTitleBlock } from '@/components/layout'
import { Button, Icon, LinkButton } from '@/components/ui'
import { useAgent } from '@/hooks/useAgent'
import { useFlowSummary } from '@/hooks/useFlowSummary'
import { useT } from '@/i18n'
import { StudioChannelsCard } from './StudioChannelsCard'
import { StudioSchedulesCard } from './StudioSchedulesCard'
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
import { PublishPlaceStep, type AlwaysOnStyle } from './PublishPlaceStep'

/** The wizard's screens: the stepper shows Check, Name and access, Done. */
export type StudioPublishScreen = 'check' | 'place' | 'access' | 'publishing' | 'done'

/** The place of an agent that is already online, else the place chosen so far. */
export function placeOf(deployment: DeploymentView | null, chosen: StudioPlace): StudioPlace {
  if (deployment === null || deployment.deployment.status === 'failed') return chosen
  return deployment.deployment.provider === 'aws' ? 'on_demand' : 'always_on'
}

/** The always-on target of an agent that is already online, else the target chosen so far. */
export function targetOf(deployment: DeploymentView | null, chosen: AlwaysOnTarget): AlwaysOnTarget {
  if (deployment === null || deployment.deployment.status === 'failed') return chosen
  return deployment.deployment.provider === 'google_cloud' ? 'google_cloud' : 'fly'
}

/** The provider of a place and a target, as `deployAgent` names it. */
export function providerOf(place: StudioPlace, target: AlwaysOnTarget): 'aws' | 'fly' | 'google_cloud' {
  if (place === 'on_demand') return 'aws'
  return target === 'google_cloud' ? 'google_cloud' : 'fly'
}

/** What `deployAgent` is sent for a place: Lambda sleeps by itself, an always-on cloud keeps running unless told to sleep, and a chat app needs it running. */
export function deployChoiceOf(place: StudioPlace, target: AlwaysOnTarget, style: AlwaysOnStyle, chatApps: ChatAppsStatus): { provider: 'aws' | 'fly' | 'google_cloud'; mode: 'always_on' | 'scale_to_zero' } {
  const provider = providerOf(place, target)
  if (provider === 'aws') return { provider, mode: 'scale_to_zero' }
  return { provider, mode: chatApps.telegram || chatApps.slack ? 'always_on' : style }
}

/** What the wizard reads before its first card. */
interface PublishContext {
  info: StudioPublishInfo
  report: CompatibilityReport
  /** The keys and abilities that go along, per place; null when the server could not say (the card is left out). */
  reviews: Partial<Record<DeployProvider, DeployReview | null>>
  /** The agent's online copy, if it has one. */
  deployment: DeploymentView | null
  isUpdate: boolean
  /** The chatbot's saved chat app tokens. */
  chatApps: ChatAppsStatus
  isChatbot: boolean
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
  place: StudioPlace
  target: AlwaysOnTarget
  /** The Google Cloud region it will run in. */
  cloudRegion: string | null
  /** Always-on copies sleep when idle (no chat app is on). */
  sleeps: boolean
  review: DeployReview | null
  agentId: string
  /** What the agent goes online with on AWS: the chat apps and times the person chose, over what it had. */
  features: OnlineFeatures
  onFeaturesChange: (features: OnlineFeatures) => void
  onPublish: () => void
  onBack: () => void
}

/** Card 2, "Name and access": the API's name, who can call it, where it runs, its limits and the keys it takes along. */
function AccessStep({ context, place, target, cloudRegion, sleeps, review, agentId, features, onFeaturesChange, onPublish, onBack }: AccessStepProps) {
  const { data: flow } = useFlowSummary(agentId)
  const words = useT()
  const t = words.studio.publish
  const { info, isUpdate, chatApps } = context
  const isAlwaysOn = place === 'always_on'
  const isGoogle = isAlwaysOn && target === 'google_cloud'
  const connected = target === 'google_cloud' ? info.alwaysOn.googleCloud.connected : info.alwaysOn.fly.connected
  const notSetUp = isAlwaysOn ? !info.alwaysOn.available || !connected : !info.roleConfigured
  const blockedReason = !info.canPublish ? t.cannotPublish : notSetUp ? t.notSetUp : review && memoryRefused(review.goesWith) ? words.abilities.online.memoryRefusedReason : null
  const chatAppNames = [chatApps.telegram ? 'Telegram' : null, chatApps.slack ? 'Slack' : null].filter((name): name is string => name !== null)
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
          <span className="text-[13px] leading-normal text-body">{isGoogle ? (sleeps ? t.whereGoogleSleepsDetail(cloudRegion ?? '') : t.whereGoogleDetail(cloudRegion ?? '')) : isAlwaysOn ? (sleeps ? t.whereAlwaysOnSleepsDetail : t.whereAlwaysOnDetail) : t.whereItRunsDetail(awsRegionLabel(info.region))}</span>
        </Card>
        <Card title={t.limits}>
          <ul className="m-0 flex list-disc flex-col gap-1 pl-5 text-[13px] leading-normal text-body">
            <li>{isAlwaysOn ? t.noTimeLimit : t.maxRequest(minutes)}</li>
            {info.runsKept !== null && <li>{t.runsKept(info.runsKept)}</li>}
            {isAlwaysOn ? chatAppNames.length > 0 && <li>{t.chatAppsOn(chatAppNames.join(', '))}</li> : <li>{t.noChatApps}</li>}
          </ul>
        </Card>
        {!isAlwaysOn && (
          <div className="col-span-full flex flex-col gap-3">
            <StudioSchedulesCard schedules={features.schedules} onChange={(schedules) => onFeaturesChange({ ...features, schedules })} inputs={flow?.inputs ?? []} available={info.schedulesAvailable} />
            {context.isChatbot && <StudioChannelsCard agentId={agentId} features={features} onChange={onFeaturesChange} />}
          </div>
        )}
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
            {isAlwaysOn ? (isUpdate ? t.updateButton : t.publishButton) : isUpdate ? t.updateToDevButton : t.publishToDevButton}
          </Button>
        )}
        <Button variant="ghost" onClick={onBack}>
          {t.back}
        </Button>
      </div>
      <DevelopersDetails>
        {isAlwaysOn ? (
          <span>
            {isGoogle ? 'Google Cloud Run' : 'Fly.io'} <code>{info.deploymentName ?? '…'}</code> · <code>{isGoogle ? (cloudRegion ?? '') : 'sin'}</code>
          </span>
        ) : (
          <span>
            AWS Lambda <code>{info.functionName ?? '…'}</code> · <code>{info.region}</code>
          </span>
        )}
      </DevelopersDetails>
    </section>
  )
}

/** Card 3, "Done": the address, the key (once) and a `curl` to try it. */
export function DoneStep({ agentId, agentName, apiAddress, outcome }: { agentId: string; agentName: string; apiAddress: string | null; outcome: DeployOutcome }) {
  const t = useT().studio.publish
  const inDev = outcome.view.deployment.environment === 'dev'
  // The server names the tidy address (`<team>.studio.graphrt.com/api/<name>`) when a front Worker serves it. Dev keeps its own address: the tidy one belongs to prod.
  const tidyAddress = inDev ? null : apiAddress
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
          <h2 className="m-0 text-[20px] font-semibold tracking-[-0.3px] text-ink">{inDev ? t.doneDevTitle(agentName) : t.doneTitle(agentName)}</h2>
          <span className="leading-normal text-body">{inDev ? t.doneDevBody : t.doneBody}</span>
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
 * compatibility checklist), Where (answers when called on AWS Lambda, or always on in the team's
 * own Fly.io account), Name and access, then progress and Done with the address, the API key shown
 * once and a `curl` example. The server picks the name and, on AWS, the role and region. An agent
 * that is already online keeps its place, so the Where card is skipped for an update.
 * `?screen=review` opens Name and access directly (an update).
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
  const [chosenPlace, setChosenPlace] = useState<StudioPlace>('on_demand')
  const [style, setStyle] = useState<AlwaysOnStyle>('always_on')
  const [chosenTarget, setChosenTarget] = useState<AlwaysOnTarget>('fly')
  const [cloudPlace, setCloudPlace] = useState<CloudPlace | null>(null)
  const [googleConnectedNow, setGoogleConnectedNow] = useState(false)
  const [chatApps, setChatApps] = useState<ChatAppsStatus>({ telegram: false, slack: false })
  const [flyConnectedNow, setFlyConnectedNow] = useState(false)
  const [loadError, setLoadError] = useState<string | null>(null)
  const [needsRelease, setNeedsRelease] = useState(false)
  const [features, setFeatures] = useState<OnlineFeatures>(noOnlineFeatures)
  const deployRun = useDeployRun(agentId)

  const showError = useCallback((error: unknown) => {
    if (isBackendErrorWithCode(error, 'needs_release')) setNeedsRelease(true)
    else setLoadError(plainErrorMessage(error))
  }, [])

  const load = useCallback(async () => {
    setLoadError(null)
    try {
      const [info, report, view, devView] = await Promise.all([getStudioPublishInfo(agentId), checkDeployCompatibility(agentId), getAgentDeployment(agentId), getAgentDeployment(agentId, 'dev')])
      // The keys card and the chat apps are extra: the wizard works without them.
      const [aws, fly, google, apps] = await Promise.all([
        getDeployReview(agentId, 'aws', 'dev').catch(() => null),
        info.alwaysOn.available ? getDeployReview(agentId, 'fly').catch(() => null) : Promise.resolve(null),
        info.alwaysOn.available ? getDeployReview(agentId, 'google_cloud').catch(() => null) : Promise.resolve(null),
        info.alwaysOn.available ? getOnlineChatApps(agentId).catch(() => ({ telegram: false, slack: false })) : Promise.resolve({ telegram: false, slack: false }),
      ])
      setChatApps(apps)
      // An update keeps the chat apps and times as they were; a first publish starts with none.
      setFeatures({ ...noOnlineFeatures, ...aws?.features })
      setContext({ info, report, reviews: { aws, fly, google_cloud: google }, deployment: view ?? devView, isUpdate: [view, devView].some((copy) => copy !== null && copy.deployment.status !== 'failed'), chatApps: apps, isChatbot: agentState.data?.kind === 'chatbot' })
    } catch (error) {
      showError(error)
    }
  }, [agentId, agentState.data?.kind, showError])

  useEffect(() => {
    void load()
  }, [load])

  const place = context ? placeOf(context.deployment, chosenPlace) : chosenPlace
  const target = context ? targetOf(context.deployment, chosenTarget) : chosenTarget
  const offersPlace = context !== null && context.info.alwaysOn.available && !context.isUpdate
  const review = context?.reviews[providerOf(place, target)] ?? null
  // An update keeps the project and region it went online in.
  const deployedPlace = context?.deployment?.place ?? null
  const cloudPlaceInUse = target === 'google_cloud' ? (context?.isUpdate ? deployedPlace : cloudPlace) : null

  async function publish() {
    if (!context) return
    setScreen('publishing')
    const { info } = context
    const { provider, mode } = deployChoiceOf(place, target, style, chatApps)
    const base = review?.features ?? noOnlineFeatures
    const succeeded = await deployRun.start(provider, {
      mode,
      area: 'asia',
      image: null,
      // An update keeps the chat page and the rest as they were; a first publish starts with none.
      features: provider === 'aws' ? features : { ...base, telegram: chatApps.telegram, slack: chatApps.slack },
      cloudPlace: provider === 'google_cloud' ? cloudPlaceInUse : null,
      // The server publishes in its own region whatever is sent; sent for the record.
      region: provider === 'aws' ? info.region : null,
      // A publish on AWS is tried in dev first. Promoting to prod is a step of its own. Always on has no dev.
      environment: provider === 'aws' ? 'dev' : undefined,
    })
    if (succeeded) setScreen('done')
  }

  const backToAgent = () => navigate(agentPath('builder', agentId))
  const title = context?.isUpdate ? t.update : t.title
  const stepLabels = offersPlace ? [t.steps.check, t.steps.place, t.steps.access, t.steps.done] : [t.steps.check, t.steps.access, t.steps.done]
  const activeStep = (() => {
    const order: StudioPublishScreen[] = offersPlace ? ['check', 'place', 'access', 'done'] : ['check', 'access', 'done']
    return Math.max(0, order.indexOf(screen === 'publishing' ? 'done' : screen))
  })()
  const sleeps = place === 'always_on' && style === 'scale_to_zero' && !chatApps.telegram && !chatApps.slack
  const goesToOwnServer = place === 'always_on' && target === 'own_server' && !context?.isUpdate
  const accessContext = context ? { ...context, chatApps: place === 'always_on' ? chatApps : { telegram: false, slack: false } } : null

  return (
    <AppShell agents={{ kind: 'list', activeAgentId: agentId }}>
      <PageFrame ariaLabel={title} className="gap-5">
        <PageTitleBlock title={title} subtitle={agentName} />
        <WizardStepper labels={stepLabels} activeIndex={activeStep} isFailed={screen === 'publishing' && deployRun.errorMessage !== null} />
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
            onContinue={() => setScreen(offersPlace ? 'place' : 'access')}
            onKeepLocal={backToAgent}
          />
        )}
        {context && screen === 'place' && (
          <PublishPlaceStep
            agentId={agentId}
            info={context.info}
            place={chosenPlace}
            onPlace={setChosenPlace}
            style={style}
            onStyle={setStyle}
            target={chosenTarget}
            onTarget={setChosenTarget}
            cloudPlace={cloudPlace}
            onCloudPlace={setCloudPlace}
            isChatbot={context.isChatbot}
            chatApps={chatApps}
            onChatApps={setChatApps}
            flyConnectedNow={flyConnectedNow}
            onFlyConnected={() => {
              setFlyConnectedNow(true)
              void load()
            }}
            googleConnectedNow={googleConnectedNow}
            onGoogleConnected={() => {
              setGoogleConnectedNow(true)
              void load()
            }}
            onContinue={() => (goesToOwnServer ? navigate(agentPath('ownServer', agentId)) : setScreen('access'))}
            onBack={() => setScreen('check')}
          />
        )}
        {accessContext && screen === 'access' && (
          <AccessStep
            context={{
              ...accessContext,
              info: {
                ...accessContext.info,
                alwaysOn: {
                  ...accessContext.info.alwaysOn,
                  fly: { ...accessContext.info.alwaysOn.fly, connected: accessContext.info.alwaysOn.fly.connected || flyConnectedNow },
                  googleCloud: { ...accessContext.info.alwaysOn.googleCloud, connected: accessContext.info.alwaysOn.googleCloud.connected || googleConnectedNow },
                },
              },
            }}
            place={place}
            target={target}
            cloudRegion={cloudPlaceInUse?.region ?? null}
            sleeps={sleeps}
            review={review}
            agentId={agentId}
            features={features}
            onFeaturesChange={setFeatures}
            onPublish={() => void publish()}
            onBack={() => (searchParams.get('screen') === 'review' ? backToAgent() : setScreen(offersPlace ? 'place' : 'check'))}
          />
        )}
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
        {screen === 'done' && deployRun.outcome && context && <DoneStep agentId={agentId} agentName={agentName} apiAddress={context.info.apiAddress} outcome={deployRun.outcome} />}
      </PageFrame>
    </AppShell>
  )
}
