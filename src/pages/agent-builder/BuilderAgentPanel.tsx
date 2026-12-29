import { Suspense, lazy, useCallback, useState, type ReactNode } from 'react'
import { getHost, hostCan } from '@/host'
import { ScreenLoading, splitPaneColumnClassName, splitPaneScrollClassName } from '@/components/layout'
import { Link, useSearchParams } from 'react-router-dom'
import type { SaveGraphResult } from '@/api/agentGraphTypes'
import type { Agent, FlowSummary } from '@/api/types'
import { TrustedHostsSection } from '@/components/TrustedHostsSection'
import { joinClassNames } from '@/components/ui'
import { agentPath, builderAskParam } from '@/routes'
import { AgentOnlinePanel, RunPlaceBadge } from '@/pages/deploy/AgentOnlinePanel'
import { useAgentDeployment } from '@/pages/deploy/useAgentDeployment'
import { StudioEnvironments } from '@/pages/studio/StudioEnvironments'
import { AgentAbilitiesSection } from './abilities/AgentAbilitiesSection'
import { AgentIdentityHeader } from './AgentIdentityHeader'
import { AgentRequirementsList, type BuilderRequirement } from './AgentRequirementsList'
import { BuilderStepCard } from './BuilderStepCard'
import { testButtonLabel } from './testButtonLabel'
import { AgentProjectCard } from '../import-project/AgentProjectCard'
import { SourceTabContent } from './SourceTabContent'
import { useAirgapped } from '@/hooks/useAirgapped'
import { useCanChange } from '@/hooks/useCanChange'
import { messages } from '@/i18n'
import { withLocalizedLabels } from '@/i18n/localized'
import { AgentClosingModelsNotice } from './AgentClosingModelsNotice'

/**
 * The Nodes tab, loaded when it first opens: it brings React Flow and the whole
 * canvas, which the Steps tab (what most visits show) never needs.
 */
const NodesView = lazy(async () => ({ default: (await import('./nodes/NodesView')).NodesView }))

const builderTabs = withLocalizedLabels([{ key: 'steps' }, { key: 'nodes' }, { key: 'runs' }, { key: 'source' }] as const, (tab) => messages().builder.tabs[tab.key])

export type BuilderTabKey = (typeof builderTabs)[number]['key']

const headerLinkBaseClassNames = 'flex h-9 shrink-0 items-center gap-1.5 whitespace-nowrap rounded-lg px-3.5 text-[13px] font-medium no-underline'
const outlineHeaderLinkClassNames = `${headerLinkBaseClassNames} border border-line-strong bg-surface !text-ink hover:bg-subtle`

/** A header link that changes things: off, with the reason, for someone who may only look. */
function ChangeLink({ to, canChange, reason, children }: { to: string; canChange: boolean; reason: string | null; children: ReactNode }) {
  if (canChange) {
    return (
      <Link to={to} className={outlineHeaderLinkClassNames}>
        {children}
      </Link>
    )
  }
  return (
    <span role="link" aria-disabled="true" title={reason ?? undefined} className={joinClassNames(outlineHeaderLinkClassNames, 'cursor-not-allowed opacity-50')}>
      {children}
    </span>
  )
}

/** Segmented Steps / Nodes / Runs / Source switcher. */
function BuilderTabList({ activeTab, onSelect }: { activeTab: BuilderTabKey; onSelect: (tab: BuilderTabKey) => void }) {
  return (
    <div role="tablist" aria-label={messages().builder.agentViews} className="flex gap-1 rounded-[10px] bg-selected p-1">
      {builderTabs.map((tab) => {
        const isActive = tab.key === activeTab
        return (
          <button
            key={tab.key}
            type="button"
            role="tab"
            id={`builder-tab-${tab.key}`}
            aria-selected={isActive}
            aria-controls={`builder-panel-${tab.key}`}
            onClick={() => onSelect(tab.key)}
            className={joinClassNames(
              'h-8 cursor-pointer rounded-[7px] border-0 px-3.5 text-[13px]',
              isActive ? 'bg-surface font-semibold text-ink' : 'bg-transparent font-medium text-body hover:text-ink',
            )}
          >
            {tab.label}
          </button>
        )
      })}
    </div>
  )
}

const testPlayIcon = (
  <svg width="14" height="14" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
    <path d="M7 4.5v15l13-7.5z" />
  </svg>
)

/**
 * History, Schedule and the primary Test action (`testLabel`: "Test with 1 place" only for
 * an agent that goes through places, "Test this agent" otherwise). While plugins are not
 * ready (`onTestBlocked` set), Test is a button that brings the chat's setup card up instead.
 * The Nodes view has its own Test in its toolbar (it runs on the canvas, with Validate and
 * the reason when it is off), so the header leaves it out there: one Test per view.
 */
function BuilderHeaderActions({ agentId, onTestBlocked, showTest, isOnline, testLabel }: { agentId: string; onTestBlocked?: () => void; showTest: boolean; isOnline: boolean; testLabel: string }) {
  const testClassNames = `${headerLinkBaseClassNames} bg-ink !text-inverse hover:bg-ink-2`
  const { canChange, reason } = useCanChange(agentId)
  const airgapped = useAirgapped()
  return (
    <div className="flex flex-wrap justify-end gap-2">
      <Link to={agentPath('agentTests', agentId)} className={outlineHeaderLinkClassNames}>
        {messages().quality.headerLink}
      </Link>
      <Link to={agentPath('learned', agentId)} className={outlineHeaderLinkClassNames}>
        {messages().learning.headerLink}
      </Link>
      {hostCan('backgroundRunner') && (
        <ChangeLink to={agentPath('scheduleAgent', agentId)} canChange={canChange} reason={reason}>
          {messages().builder.schedule}
        </ChangeLink>
      )}
      {!airgapped && (
        <ChangeLink to={agentPath('putOnline', agentId)} canChange={canChange} reason={reason}>
          {getHost().kind === 'web' ? (isOnline ? messages().studio.publish.update : messages().studio.publish.menuLink) : isOnline ? messages().builder.whereItRuns : messages().builder.putItOnline}
        </ChangeLink>
      )}
      {!showTest ? null : onTestBlocked ? (
        <>
          <button type="button" aria-describedby="test-needs-plugins" onClick={onTestBlocked} className={joinClassNames(testClassNames, 'cursor-pointer border-0')}>
            {testPlayIcon}
            {testLabel}
          </button>
          <span id="test-needs-plugins" className="sr-only">
            {messages().builder.setUpThePluginsThisAgent}
          </span>
        </>
      ) : (
        <Link to={agentPath('testRun', agentId)} className={testClassNames}>
          {testPlayIcon}
          {testLabel}
        </Link>
      )}
    </div>
  )
}

interface StepsTabContentProps {
  agentId: string
  flowSummary: FlowSummary | null
  flowSummaryError: Error | null
  highlightedStepIds: Set<string>
  requirements: BuilderRequirement[]
  onSaveSecret?: (secretName: string, value: string) => Promise<void>
  onSaveSetting?: (settingName: string, value: string) => Promise<void>
  onShowPluginSetup?: () => void
  onPluginSessionChange?: () => unknown
}

function StepsTabContent({ agentId, flowSummary, flowSummaryError, highlightedStepIds, requirements, onSaveSecret, onSaveSetting, onShowPluginSetup, onPluginSessionChange }: StepsTabContentProps) {
  if (flowSummaryError) return <p className="m-0 text-muted">{messages().builder.couldNotReadTheSteps}{' '}{flowSummaryError.message}</p>
  if (!flowSummary) return <p className="m-0 text-muted">{messages().builder.loadingSteps}</p>
  return (
    <>
      <ol className="m-0 flex list-none flex-col gap-2 p-0">
        {flowSummary.steps.map((flowStep, stepIndex) => (
          <BuilderStepCard key={flowStep.id} flowStep={flowStep} number={stepIndex + 1} isChanged={highlightedStepIds.has(flowStep.id)} />
        ))}
      </ol>
      <AgentRequirementsList agentId={agentId} requirements={requirements} onSaveSecret={onSaveSecret} onSaveSetting={onSaveSetting} onShowPluginSetup={onShowPluginSetup} onPluginSessionChange={onPluginSessionChange} />
    </>
  )
}

function RunsTabContent({ agentId, testLabel }: { agentId: string; testLabel: string }) {
  return (
    <div className="flex flex-col items-start gap-3 rounded-xl border border-dashed border-line-strong bg-surface p-6">
      <span className="font-semibold">{messages().builder.noRunsYet}</span>
      <span className="text-body">{messages().builder.testItWithOnePlaceFirst}</span>
      <Link to={agentPath('testRun', agentId)} className="font-medium">
        {testLabel}
      </Link>
    </div>
  )
}

/**
 * "Ask the builder about this" from the Nodes canvas: hands the text to the chat box
 * through the `ask` param (the builder page pre-fills it and never sends it), or only
 * focuses the chat box when there is no text ("Write in chat").
 */
function useAskBuilder(): (text: string) => void {
  const [, setSearchParams] = useSearchParams()
  return useCallback(
    (text: string) => {
      if (text.trim()) {
        setSearchParams(
          (currentParams) => {
            const nextParams = new URLSearchParams(currentParams)
            nextParams.set(builderAskParam, text)
            return nextParams
          },
          { replace: true },
        )
        return
      }
      document.querySelector<HTMLTextAreaElement>('section[aria-label="Chat"] textarea')?.focus()
    },
    [setSearchParams],
  )
}

interface BuilderAgentPanelProps {
  agent: Agent
  /** A step of the Nodes tab to select and bring into view when it opens (from a figure's source card). */
  openNodeId?: string | null
  flowSummary: FlowSummary | null
  flowSummaryError: Error | null
  highlightedStepIds: Set<string>
  requirements: BuilderRequirement[]
  /** Saves a workflow secret pasted in the "Needs" box. */
  onSaveSecret?: (secretName: string, value: string) => Promise<void>
  /** Saves a plain setting typed in the "Needs" box (a website address), as part of the agent. */
  onSaveSetting?: (settingName: string, value: string) => Promise<void>
  /** Shows the plugin setup card in the chat ("Set up in chat" and Test while plugins are not ready). */
  onShowPluginSetup?: () => void
  /** Reloads the plugin requirements after the WhatsApp QR link in the "Needs" box ends. */
  onPluginSessionChange?: () => unknown
  /** False while a plugin the agent needs is not ready: Test then shows the setup card instead of starting. */
  arePluginsReady?: boolean
  /** Reloads the agent after it was renamed. */
  onAgentRenamed?: () => Promise<void> | void
  /** After the Nodes view saved a version: reload the agent, steps and chat. */
  onGraphSaved?: (result: SaveGraphResult) => void
  /** After an ability change saved a version: reload the agent, steps and chat. */
  onAbilitiesSaved?: () => void
  /** "Fix with builder" in the Nodes view: prefills the chat box (the user sends it). */
  onAskBuilder?: (request: string) => void
  /** Folds the chat into its rail (offered in the Nodes view when the canvas is narrow); absent when it is folded. */
  onFoldChat?: () => void
  /** The open tab when the page controls it (the chat narrows in Nodes); uncontrolled without it. */
  activeTab?: BuilderTabKey
  onActiveTabChange?: (tab: BuilderTabKey) => void
}

/**
 * Right column of screen 04: tabs, actions, the agent's steps and what it needs connected.
 * The Nodes tab shows the same steps as an editable graph (`./nodes`).
 */
export function BuilderAgentPanel({
  agent,
  openNodeId = null,
  flowSummary,
  flowSummaryError,
  highlightedStepIds,
  requirements,
  onSaveSecret,
  onSaveSetting,
  onShowPluginSetup,
  onPluginSessionChange,
  arePluginsReady,
  onAgentRenamed,
  onGraphSaved,
  onAbilitiesSaved,
  onAskBuilder,
  onFoldChat,
  activeTab: controlledTab,
  onActiveTabChange,
}: BuilderAgentPanelProps) {
  const [uncontrolledTab, setUncontrolledTab] = useState<BuilderTabKey>('steps')
  const activeTab = controlledTab ?? uncontrolledTab
  const setActiveTab = useCallback(
    (tab: BuilderTabKey) => {
      setUncontrolledTab(tab)
      onActiveTabChange?.(tab)
    },
    [onActiveTabChange],
  )
  const askBuilder = useAskBuilder()
  const deployment = useAgentDeployment(agent.id, agent.currentVersion)
  const onlineView = deployment.view
  const testLabel = testButtonLabel(flowSummary)

  return (
    <section aria-label={messages().builder.agent} className={`box-border flex min-w-0 flex-[1_1_440px] flex-col bg-subtle ${splitPaneColumnClassName}`}>
      <header className={joinClassNames('box-border flex min-h-16 flex-wrap items-center justify-between gap-3 border-b border-line py-3', activeTab === 'nodes' ? 'px-4' : 'px-6')}>
        <BuilderTabList activeTab={activeTab} onSelect={setActiveTab} />
        <BuilderHeaderActions agentId={agent.id} onTestBlocked={arePluginsReady === false ? onShowPluginSetup : undefined} showTest={activeTab !== 'nodes'} isOnline={onlineView !== null && onlineView.deployment.status !== 'failed'} testLabel={testLabel} />
      </header>

      {activeTab === 'nodes' ? (
        <div role="tabpanel" id="builder-panel-nodes" aria-labelledby="builder-tab-nodes" className="flex min-h-0 flex-1 flex-col">
          <Suspense fallback={<ScreenLoading label={messages().builder.loadingTheNodes} className="min-h-0" />}>
            <NodesView agent={agent} openNodeId={openNodeId} onGraphSaved={onGraphSaved} pluginRequirements={requirements} onAskBuilder={onAskBuilder ?? askBuilder} arePluginsReady={arePluginsReady !== false} onShowPluginSetup={onShowPluginSetup} onFoldChat={onFoldChat} />
          </Suspense>
        </div>
      ) : (
        <div role="tabpanel" id={`builder-panel-${activeTab}`} aria-labelledby={`builder-tab-${activeTab}`} className={`flex flex-col gap-6 p-6 ${splitPaneScrollClassName}`}>
          <div className="flex flex-col gap-1">
            <AgentIdentityHeader agent={agent} onRenamed={onAgentRenamed ?? (() => undefined)} />
            <span className="flex flex-wrap items-center gap-2 text-body">
              <RunPlaceBadge view={onlineView} />
              {onlineView && onlineView.deployment.status !== 'failed' ? `on ${onlineView.providerName}` : messages().builder.startedByHand}
            </span>
          </div>
          {activeTab === 'steps' && <AgentClosingModelsNotice agent={agent} isOnline={onlineView !== null && onlineView.deployment.status !== 'failed'} onlineHasChanges={onlineView?.hasChanges ?? false} onlineVersion={onlineView?.deployment.deployedAgentVersion ?? null} onSwitched={onAbilitiesSaved} />}
          {activeTab === 'steps' && onlineView && (getHost().kind === 'web' ? <StudioEnvironments agentId={agent.id} agentName={agent.name} onChange={() => void deployment.reload()} /> : <AgentOnlinePanel agentId={agent.id} agentName={agent.name} view={onlineView} onViewChange={deployment.setView} />)}
          {activeTab === 'steps' && (
            <StepsTabContent
              agentId={agent.id}
              flowSummary={flowSummary}
              flowSummaryError={flowSummaryError}
              highlightedStepIds={highlightedStepIds}
              requirements={requirements}
              onSaveSecret={onSaveSecret}
              onSaveSetting={onSaveSetting}
              onShowPluginSetup={onShowPluginSetup}
              onPluginSessionChange={onPluginSessionChange}
            />
          )}
          {activeTab === 'steps' && <AgentAbilitiesSection agentId={agent.id} agentVersion={agent.currentVersion} onSaved={onAbilitiesSaved} />}
          {activeTab === 'steps' && <TrustedHostsSection agentId={agent.id} />}
          {activeTab === 'steps' && <AgentProjectCard agentId={agent.id} onReloaded={() => void onAgentRenamed?.()} />}
          {activeTab === 'runs' && <RunsTabContent agentId={agent.id} testLabel={testLabel} />}
          {activeTab === 'source' && <SourceTabContent agentId={agent.id} agentName={agent.name} agentVersion={agent.currentVersion} flowYaml={agent.flowYaml} onSaved={onAbilitiesSaved} />}
        </div>
      )}
    </section>
  )
}
