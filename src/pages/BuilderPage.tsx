import { getHost } from '@/host'
import { useCallback, useEffect, useRef, useState } from 'react'
import { useLocation, useNavigate, useParams, useSearchParams } from 'react-router-dom'
import type { Agent } from '@/api/types'
import { AppShell, splitPaneMainClassName, type SidebarProps } from '@/components/layout'
import { useAgent } from '@/hooks/useAgent'
import { useFlowSummary } from '@/hooks/useFlowSummary'
import { useRemoteAgentChanges } from '@/hooks/useRemoteAgentChanges'
import { setAgentSetting, setWorkflowSecret } from '@/api/credentials'
import { useProviderStatuses } from '@/hooks/useProviderStatuses'
import { useWorkflowSecrets } from '@/hooks/useWorkflowSecrets'
import { describeError } from '@/lib/agentDisplay'
import { agentPath, builderNodeParam, builderTabParam, sampleAgentId } from '@/routes'
import { BuilderAgentPanel, type BuilderTabKey } from './agent-builder/BuilderAgentPanel'
import { BuilderChatPanel } from './agent-builder/BuilderChatPanel'
import { listBuilderRequirements, listPluginSetupRequirements } from './agent-builder/builderRequirements'
import { focusPluginSetupMessage, PluginRequirementsMessage } from './agent-builder/PluginRequirementsMessage'
import { TestRunCard } from './agent-builder/TestRunCard'
import { isTestRunRequested } from './agent-builder/testRunRequest'
import { useTestRun } from './agent-builder/useTestRun'
import { useAgentRevisions } from './agent-builder/useAgentRevisions'
import { useBuilderAskDraft, type BuilderAskDraft } from './agent-builder/useBuilderAskDraft'
import { useBuilderHistory } from './agent-builder/useBuilderHistory'
import { usePluginSetup } from './agent-builder/usePluginSetup'
import { usePluginSetupPlacement } from './agent-builder/usePluginSetupPlacement'
import { isMacPlatform } from './agent-builder/nodes/flow/shortcuts'
import { isChatToggleShortcut, useChatRailPreference } from './agent-builder/useChatRailPreference'
import { useChatPanelWidth } from './agent-builder/useChatPanelWidth'
import { messages } from '@/i18n'
import { localizedRecord } from '@/i18n/localized'

const draftStatusLabels: Readonly<Partial<Record<Agent['status'], string>>> = localizedRecord(() => (getHost().kind === 'web' ? messages().builder.studioDraftStatus : messages().builder.draftStatus))

/** Drafts and tested agents are highlighted on their own; active and paused ones show in the full list. */
function getSidebarAgents(agentId: string, agent: Agent | null): SidebarProps['agents'] {
  const draftStatus = agent ? draftStatusLabels[agent.status] : undefined
  if (agent && draftStatus) return { kind: 'draft', name: agent.name, status: draftStatus, agentId }
  return { kind: 'list', activeAgentId: agentId }
}

/** The tab named by `?tab=` ("Start from scratch" opens Nodes); Steps for anything else. */
function firstBuilderTab(requested: string | null): BuilderTabKey {
  return requested === 'nodes' || requested === 'runs' || requested === 'source' ? requested : 'steps'
}

/** Shown in the agent column while the agent loads or when it cannot be read. */
function AgentPanelMessage({ children }: { children: string }) {
  return (
    <section aria-label={messages().builder.agent} className="box-border flex min-w-0 flex-[1_1_440px] flex-col gap-2 bg-subtle p-6">
      <p className="m-0 text-muted">{children}</p>
    </section>
  )
}

/**
 * Screen 04 · Builder for the agent in the `:agentId` route. Loads the agent, its flow
 * summary and the plugins it needs: chat on the left sends changes through `reviseAgent` (with Undo / Redo for the
 * last one, highlighting the steps it changed), and on the right the steps, the
 * connections and plugins it needs, and the History / Schedule / Test actions. Plugins are
 * approved, downloaded and set up in the chat (a card on open and after revisions that add
 * them); while they are not ready, Test brings that card up instead of starting. An `?ask=`
 * request ("Ask the builder to fix this step") is prefilled in the chat box, not sent.
 */
export function BuilderPage() {
  const agentId = useParams().agentId ?? sampleAgentId
  const agentState = useAgent(agentId)
  const flowSummaryState = useFlowSummary(agentId)
  const { data: providerSetup } = useProviderStatuses()
  const workflowSecretsState = useWorkflowSecrets(agentId)
  const reloadWorkflowSecrets = workflowSecretsState.reload
  const saveWorkflowSecret = useCallback(
    async (secretName: string, value: string) => {
      await setWorkflowSecret(secretName, value)
      await reloadWorkflowSecrets()
    },
    [reloadWorkflowSecrets],
  )
  const urlAskDraft = useBuilderAskDraft()
  const [askDraft, setAskDraft] = useState<BuilderAskDraft | null>(null)
  useEffect(() => {
    if (urlAskDraft) setAskDraft((current) => ({ text: urlAskDraft.text, sequence: (current?.sequence ?? 0) + 1 }))
  }, [urlAskDraft])
  // The Nodes view narrows the chat to 360px (spec A); every tab can fold it to a rail, and the
  // viewer can drag its edge to another width.
  const [searchParams] = useSearchParams()
  const [activeTab, setActiveTab] = useState<BuilderTabKey>(() => firstBuilderTab(searchParams.get(builderTabParam)))
  // Read once: the step stays selected while the person works, and a refresh opens the same view.
  const [openNodeId] = useState<string | null>(() => searchParams.get(builderNodeParam))
  const chatRail = useChatRailPreference(activeTab === 'nodes')
  const chatWidth = useChatPanelWidth()
  const { setCollapsed: setChatCollapsed, toggle: toggleChat } = chatRail
  const isMac = isMacPlatform()
  const toggleShortcutLabel = isMac ? '⌘' : 'Ctrl+'
  useEffect(() => {
    function onKeyDown(event: KeyboardEvent) {
      if (!isChatToggleShortcut(event, isMac)) return
      event.preventDefault()
      toggleChat()
    }
    window.addEventListener('keydown', onKeyDown)
    return () => window.removeEventListener('keydown', onKeyDown)
  }, [isMac, toggleChat])
  const chatLayout = chatRail.isCollapsed ? 'rail' : activeTab === 'nodes' ? 'narrow' : 'wide'
  // "Fix with builder" in the Nodes view: the same prefill, left for the user to send (the chat opens for it).
  const prefillChat = useCallback(
    (text: string) => {
      setChatCollapsed(false)
      setAskDraft((current) => ({ text, sequence: (current?.sequence ?? 0) + 1 }))
    },
    [setChatCollapsed],
  )
  const pluginSetup = usePluginSetup(agentId)
  const pluginSetupPlacement = usePluginSetupPlacement(agentId, pluginSetup)
  const { placeAfterRevision, ensurePlaced } = pluginSetupPlacement
  const reloadPluginRequirements = pluginSetup.reload
  const pluginSetupMessageRef = useRef<HTMLDivElement>(null)
  const isChatFolded = chatLayout === 'rail'
  const showPluginSetup = useCallback(() => {
    // A folded chat opens first; the card is focusable once it shows on the next render.
    if (isChatFolded) setChatCollapsed(false)
    if (pluginSetupMessageRef.current && !isChatFolded) {
      focusPluginSetupMessage(pluginSetupMessageRef.current)
      return
    }
    // The card mounts on this click (or the chat unfolds): focus it once it is in the chat.
    if (!pluginSetupMessageRef.current) ensurePlaced()
    window.setTimeout(() => focusPluginSetupMessage(pluginSetupMessageRef.current), 0)
  }, [ensurePlaced, setChatCollapsed, isChatFolded])
  const reloadAgent = agentState.reload
  const reloadFlowSummary = flowSummaryState.reload
  // A revision may add or drop `env.*` values and plugin steps, so secrets and plugins reload with the steps.
  const reloadAgentAndSteps = useCallback(
    async (savedExchangeId: number | null) => {
      const reloadPlugins = savedExchangeId === null ? reloadPluginRequirements() : placeAfterRevision(savedExchangeId)
      await Promise.all([reloadAgent(), reloadFlowSummary(), reloadWorkflowSecrets(), reloadPlugins])
    },
    [reloadAgent, reloadFlowSummary, reloadWorkflowSecrets, reloadPluginRequirements, placeAfterRevision],
  )
  // Someone else changed this agent (team or Studio): name, steps, needs and the graph show the new version.
  useRemoteAgentChanges(agentId, () => reloadAgentAndSteps(null))
  // A plain setting (a website address) is saved in the agent as a new version: steps and Needs reload.
  const saveAgentSetting = useCallback(
    async (settingName: string, value: string) => {
      await setAgentSetting(agentId, settingName, value)
      await reloadAgentAndSteps(null)
    },
    [agentId, reloadAgentAndSteps],
  )
  const builderHistory = useBuilderHistory(agentId)
  // "Test run": a freshly built agent is run once on sample data before the person tries it.
  const testRun = useTestRun({ agentId, onAgentFixed: useCallback(() => reloadAgentAndSteps(null), [reloadAgentAndSteps]) })
  const navigate = useNavigate()
  const location = useLocation()
  const startTestRun = testRun.start
  const wasTestRunRequested = isTestRunRequested(location.state)
  const hasStartedTestRef = useRef(false)
  const isAgentLoaded = agentState.data !== null
  useEffect(() => {
    if (!wasTestRunRequested || !isAgentLoaded || hasStartedTestRef.current) return
    hasStartedTestRef.current = true
    // The request is spent: coming back to this agent later does not run it again.
    navigate({ pathname: location.pathname, search: location.search }, { replace: true, state: null })
    void startTestRun('fixture')
  }, [wasTestRunRequested, isAgentLoaded, navigate, location.pathname, location.search, startTestRun])
  const revisions = useAgentRevisions({ agentId, currentVersion: agentState.data?.currentVersion ?? null, onAgentChanged: reloadAgentAndSteps })

  const agent = agentState.data
  const flowSummary = flowSummaryState.data
  const requirements = [
    ...listBuilderRequirements(agentId, flowSummary?.modelProviders ?? [], providerSetup?.statuses ?? null, workflowSecretsState.data),
    ...listPluginSetupRequirements(pluginSetup.requirements),
  ]

  return (
    <AppShell agents={getSidebarAgents(agentId, agent)} runnerStatus={messages().builder.onlineOpenaiConnected} mainClassName={splitPaneMainClassName}>
      <BuilderChatPanel
        agent={agent}
        steps={flowSummary?.steps ?? []}
        openingExplanation={builderHistory.openingExplanation}
        savedMessages={builderHistory.laterMessages}
        exchanges={revisions.exchanges}
        latestRevision={revisions.latestRevision}
        isBusy={revisions.isBusy}
        undoErrorMessage={revisions.undoErrorMessage}
        onSubmitRequest={(request, origin, sentFiles) => void revisions.sendChangeRequest(request, origin, sentFiles)}
        onToggleUndo={() => void revisions.toggleUndo()}
        onStopRequest={() => void revisions.stopChangeRequest()}
        isStopping={revisions.isStopping}
        pluginSetupAnchor={pluginSetupPlacement.anchor}
        testRunCard={<TestRunCard state={testRun.state} onContinue={() => navigate(agentPath('testRun', agentId))} onFixInChat={prefillChat} onRun={(mode) => void startTestRun(mode)} />}
        askDraft={askDraft}
        pluginSetupMessage={<PluginRequirementsMessage ref={pluginSetupMessageRef} setup={pluginSetup} />}
        layout={chatLayout}
        onToggleCollapsed={chatRail.toggle}
        widthPx={chatWidth.width}
        resize={{ limits: chatWidth.limits, onResize: chatWidth.setWidth, onReset: chatWidth.reset }}
        toggleShortcutLabel={toggleShortcutLabel}
      />
      {agent ? (
        <BuilderAgentPanel
          agent={agent}
          flowSummary={flowSummary}
          flowSummaryError={flowSummaryState.error}
          highlightedStepIds={revisions.highlightedStepIds}
          requirements={requirements}
          onSaveSecret={saveWorkflowSecret}
          onSaveSetting={saveAgentSetting}
          onShowPluginSetup={showPluginSetup}
          onPluginSessionChange={reloadPluginRequirements}
          arePluginsReady={pluginSetup.isReady !== false}
          onAgentRenamed={reloadAgent}
          onGraphSaved={(result) => {
            if (result.saved) revisions.recordNodesEdit(result)
            void reloadAgentAndSteps(null)
          }}
          onAbilitiesSaved={() => void reloadAgentAndSteps(null)}
          onAskBuilder={prefillChat}
          openNodeId={openNodeId}
          onFoldChat={activeTab === 'nodes' && !chatRail.isCollapsed ? () => setChatCollapsed(true) : undefined}
          activeTab={activeTab}
          onActiveTabChange={setActiveTab}
        />
      ) : (
        <AgentPanelMessage>{agentState.error ? messages().builder.couldNotLoadThisAgentReason(describeError(agentState.error)) : messages().builder.loadingAgent}</AgentPanelMessage>
      )}
    </AppShell>
  )
}
