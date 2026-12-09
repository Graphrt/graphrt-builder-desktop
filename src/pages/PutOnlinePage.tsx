import { useCallback, useEffect, useRef, useState } from 'react'
import { useNavigate, useParams, useSearchParams } from 'react-router-dom'
import { checkDeployCompatibility, getAgentDeployment, getDeployReview, listDeployAccounts, listOwnServers } from '@/api/deploy'
import type { CompatibilityReport, DeployAccount, DeployProvider, DeployReview } from '@/api/deployTypes'
import { AppShell, PageFrame, PageTitleBlock } from '@/components/layout'
import { Button, LinkButton } from '@/components/ui'
import { getHost } from '@/host'
import { AirgappedNotice } from '@/components/AirgappedNotice'
import { useAirgapped } from '@/hooks/useAirgapped'
import { isBackendErrorWithCode } from '@/api/client'
import { useAgent } from '@/hooks/useAgent'
import { agentPath, sampleAgentId } from '@/routes'
import { CompatibilityChecklist } from './deploy/CompatibilityChecklist'
import { plainErrorMessage } from './deploy/deployDisplay'
import { DeployDoneView, DeployProgressView } from './deploy/DeployProgress'
import { ProviderList } from './deploy/ProviderList'
import { ReviewStep, type DeployChoice } from './deploy/ReviewStep'
import { useDeployRun } from './deploy/useDeployRun'
import { WhereStep, type RunPlace } from './deploy/WhereStep'
import { WizardStepper } from './deploy/WizardStepper'
import { StudioPublishPage } from './studio/StudioPublishPage'
import { DeployReleaseNotice } from './quality/DeployReleaseNotice'
import { messages } from '@/i18n'
import { withLocalizedLabels } from '@/i18n/localized'

/** The wizard's screens; the stepper shows Where (where + check), Provider and Review. */
export type PutOnlineScreen = 'where' | 'check' | 'provider' | 'review' | 'deploying' | 'done'

const stepperSteps = withLocalizedLabels(
  [
    { key: 'where', screens: ['where', 'check'] },
    { key: 'provider', screens: ['provider'] },
    { key: 'review', screens: ['review'] },
  ] as const,
  (step) => messages().deploy.stepper[step.key],
)

/** Which step of the stepper `screen` belongs to. */
function stepIndexOf(screen: PutOnlineScreen): number {
  return stepperSteps.findIndex((step) => (step.screens as readonly string[]).includes(screen))
}

/**
 * Screens 57–64 · Put it online for the agent in `:agentId`: Where (This computer / Online / My
 * own server), the compatibility checklist, Provider (Connect opens a popup), Review, then
 * progress and the done state. `?screen=review` opens Review directly ("Update with latest
 * changes"), with the online copy's provider and settings.
 */
export function PutOnlinePage() {
  // Graphrt Studio publishes to the team's AWS Lambda only: its own three-card wizard.
  const airgapped = useAirgapped()
  if (getHost().kind === 'web') return airgapped ? <AirgappedPutOnline /> : <StudioPublishPage />
  return <DesktopPutOnlinePage />
}

/** Studio without the internet: nothing to publish to, so the page says why instead of a wizard that cannot finish. */
function AirgappedPutOnline() {
  const agentId = useParams().agentId ?? sampleAgentId
  return (
    <AppShell>
      <PageFrame>
        <AirgappedNotice what="publish" />
        <LinkButton to={agentPath('builder', agentId)} variant="secondary" size="sm" className="mt-3 w-fit">
          {messages().studio.publish.backToAgent}
        </LinkButton>
      </PageFrame>
    </AppShell>
  )
}

function DesktopPutOnlinePage() {
  const agentId = useParams().agentId ?? sampleAgentId
  const [searchParams] = useSearchParams()
  const navigate = useNavigate()
  const agentState = useAgent(agentId)
  const agent = agentState.data
  const [screen, setScreen] = useState<PutOnlineScreen>(searchParams.get('screen') === 'review' ? 'review' : 'where')
  const [place, setPlace] = useState<RunPlace>('online')
  const [report, setReport] = useState<CompatibilityReport | null>(null)
  const [accounts, setAccounts] = useState<DeployAccount[] | null>(null)
  const [provider, setProvider] = useState<DeployProvider>('fly')
  const [review, setReview] = useState<DeployReview | null>(null)
  const [isUpdate, setIsUpdate] = useState(false)
  const [serverCount, setServerCount] = useState(0)
  const [loadError, setLoadError] = useState<string | null>(null)
  const [needsRelease, setNeedsRelease] = useState(false)
  const deployRun = useDeployRun(agentId)
  const lastChoice = useRef<DeployChoice | null>(null)

  const loadAccounts = useCallback(async () => setAccounts(await listDeployAccounts()), [])
  const loadReport = useCallback(async () => setReport(await checkDeployCompatibility(agentId)), [agentId])
  const loadReview = useCallback(async (chosen: DeployProvider) => setReview(await getDeployReview(agentId, chosen)), [agentId])

  useEffect(() => {
    void listOwnServers().then((servers) => setServerCount(servers.length)).catch(() => setServerCount(0))
    void loadAccounts().catch((error) => setLoadError(plainErrorMessage(error)))
    void getAgentDeployment(agentId).then((view) => {
      if (!view) return
      setIsUpdate(view.deployment.status !== 'failed')
      setProvider(view.deployment.provider)
      if (searchParams.get('screen') === 'review') {
        loadReview(view.deployment.provider).catch((error: unknown) => {
          if (isBackendErrorWithCode(error, 'needs_release')) setNeedsRelease(true)
          else setLoadError(plainErrorMessage(error))
        })
      }
    })
  }, [agentId, loadAccounts, loadReview, searchParams])

  async function goTo(nextScreen: PutOnlineScreen) {
    setLoadError(null)
    try {
      if (nextScreen === 'check') await loadReport()
      if (nextScreen === 'review') await loadReview(provider)
      setScreen(nextScreen)
    } catch (error) {
      if (isBackendErrorWithCode(error, 'needs_release')) setNeedsRelease(true)
      else setLoadError(plainErrorMessage(error))
    }
  }

  function leaveWhere() {
    if (place === 'local') navigate(agentPath('builder', agentId))
    else if (place === 'own_server') navigate(agentPath('ownServer', agentId))
    else void goTo('check')
  }

  async function confirm(choice: DeployChoice) {
    lastChoice.current = choice
    setScreen('deploying')
    const succeeded = await deployRun.start(provider, choice)
    if (succeeded) setScreen('done')
  }

  const agentName = agent?.name ?? messages().lib.thisAgent
  const selectedAccount = accounts?.find((account) => account.provider === provider)

  return (
    <AppShell agents={{ kind: 'list', activeAgentId: agentId }}>
      <PageFrame ariaLabel={messages().deploy.putItOnline} className="gap-5">
        <PageTitleBlock title={messages().deploy.putItOnline} subtitle={agentName} />
        {screen !== 'deploying' && screen !== 'done' && <WizardStepper labels={stepperSteps.map((step) => step.label)} activeIndex={stepIndexOf(screen)} />}
        {screen !== 'deploying' && screen !== 'done' && <DeployReleaseNotice agentId={agentId} needsRelease={needsRelease} />}
        {loadError && (
          <p role="alert" className="m-0 rounded-[12px] border border-danger-line bg-danger-tint px-4 py-3 text-danger-deep">
            {loadError}
          </p>
        )}
        {screen === 'where' && (
          <WhereStep agentName={agentName} selectedPlace={place} onSelect={setPlace} connectedServerCount={serverCount} onNext={leaveWhere} onCancel={() => navigate(agentPath('builder', agentId))} />
        )}
        {screen === 'check' && report && (
          <CompatibilityChecklist
            agentId={agentId}
            agentName={agentName}
            report={report}
            onRecheck={async () => {
              await Promise.all([loadReport(), agentState.reload()])
            }}
            onContinue={() => setScreen('provider')}
            onKeepLocal={() => navigate(agentPath('builder', agentId))}
          />
        )}
        {screen === 'provider' && (
          <section aria-label={messages().deploy.whereOnline} className="flex flex-col gap-4">
            <div className="flex flex-col gap-1">
              <h2 className="m-0 text-[20px] font-semibold tracking-[-0.2px]">{messages().deploy.whereOnline}</h2>
              <span className="text-body">{messages().deploy.yourAgentRunsInYourOwn}</span>
            </div>
            {accounts ? <ProviderList accounts={accounts} selectedProvider={provider} onSelect={setProvider} onAccountsChanged={() => void loadAccounts()} /> : <p className="m-0 text-muted">{messages().deploy.loadingProviders}</p>}
            <div className="flex flex-wrap items-center gap-2">
              <Button onClick={() => void goTo('review')} disabled={!selectedAccount?.connected}>
                {messages().deploy.next}
              </Button>
              <Button variant="ghost" onClick={() => setScreen('check')}>
                {messages().deploy.back}
              </Button>
              {!selectedAccount?.connected && <span className="text-[13px] text-muted">{messages().deploy.connect}{' '}{selectedAccount?.displayName ?? messages().deploy.aProvider} {messages().deploy.toContinue}</span>}
            </div>
          </section>
        )}
        {screen === 'review' &&
          (review ? (
            <ReviewStep
              agentName={agentName}
              review={review}
              isUpdate={isUpdate}
              onCliChanged={(cli) => {
                // What goes online with it depends on the tools: the Review is read again once
                // they are here, and stays without them (so it cannot be confirmed) until it is.
                if (cli.status !== 'installed') {
                  setReview({ ...review, cli })
                  return
                }
                setLoadError(null)
                // Still "installing" (no second download) while it is read again.
                setReview({ ...review, cli: { ...cli, status: 'installing' } })
                loadReview(review.provider).catch((error: unknown) => {
                  // Back as it was: the download can be asked again, the old Review not confirmed.
                  setReview(review)
                  if (isBackendErrorWithCode(error, 'needs_release')) setNeedsRelease(true)
                  else setLoadError(plainErrorMessage(error))
                })
              }}
              onBack={() => (isUpdate && searchParams.get('screen') === 'review' ? navigate(agentPath('builder', agentId)) : setScreen('provider'))}
              onConfirm={(choice) => void confirm(choice)}
            />
          ) : (
            <p className="m-0 text-muted">{messages().deploy.loadingTheReview}</p>
          ))}
        {screen === 'deploying' && (
          <DeployProgressView
            stepStates={deployRun.stepStates}
            logLines={deployRun.logLines}
            errorMessage={deployRun.errorMessage}
            problem={deployRun.problem}
            isCancelling={deployRun.isCancelling}
            onCancel={() => void deployRun.cancel()}
            onRetry={() => (lastChoice.current ? void confirm(lastChoice.current) : setScreen('review'))}
          />
        )}
        {screen === 'done' && deployRun.outcome && <DeployDoneView agentId={agentId} agentName={agentName} outcome={deployRun.outcome} />}
      </PageFrame>
    </AppShell>
  )
}
