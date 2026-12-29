import type { AgentKind } from '@/api/types'

/**
 * Every screen in the graphrt desktop flow, keyed by its number on the design canvas.
 * Pages link to each other through these paths, so change them here only.
 */
export const routePaths = {
  welcome: '/welcome', // 01
  newAgent: '/new', // 02, how to start: import, from scratch or with AI
  describeAgent: '/new/describe', // 02b, describe the job to AI (and the templates)
  generating: '/new/building', // 03
  builder: '/agents/maps-leads/steps', // 04
  connectWhatsApp: '/agents/maps-leads/connect-whatsapp', // 05
  testRun: '/agents/maps-leads/test', // 06
  runResult: '/agents/maps-leads/test-result', // 07
  scheduleAgent: '/agents/maps-leads/schedule', // 08
  home: '/home', // 09
  scheduler: '/schedule', // 10
  chain: '/agents/leads-recap', // 11
  agentAsStep: '/agents/leads-recap/add-step', // 12
  team: '/agents/sales-team', // 13
  chatbotSetup: '/agents/catering-assistant', // 14
  inbox: '/inbox', // 15
  chatDetail: '/inbox/conversation', // 16
  knowledge: '/knowledge', // 17
  knowledgeDetail: '/knowledge/menu-and-prices', // 18
  batchApproval: '/runs/review', // 19
  runs: '/runs', // 20
  connections: '/connections', // 21
  settings: '/settings', // 22
  errorStates: '/runs/problems', // 23
  versionHistory: '/agents/maps-leads/history', // 24
  agentTests: '/agents/maps-leads/tests', // 71, Test & release: Test
  agentReleases: '/agents/maps-leads/releases', // 72, Test & release: Release
  learned: '/agents/maps-leads/learned', // 70, What this agent learned
  menuBar: '/menu-bar', // 25
  plugins: '/plugins', // 26, moved out of Connections (21) into its own sidebar item
  skills: '/skills', // 68, Skills (your skills and the catalog's)
  skillCreate: '/skills/new', // 69, Create a skill (wizard)
  putOnline: '/agents/maps-leads/online', // 57-64, Put it online (Where, Provider, Review, progress, done)
  ownServer: '/agents/maps-leads/own-server', // 67, My own server (For IT teams)
  screenIndex: '/screens',
} as const

export type RouteKey = keyof typeof routePaths

/**
 * The old address of the plugins list (Connections → Advanced → Plugins). Connections
 * redirects it to {@link routePaths.plugins} so saved links keep working.
 */
export const legacyConnectionsPluginsSection = 'plugins'

/**
 * Tabs of Connections (21), each at its own address so it deep-links and survives a refresh.
 * `apps` only shows in the browser preview, which has sample app accounts.
 */
export type ConnectionsTab = 'models' | 'secrets' | 'mcp' | 'online' | 'apps'

/** Route pattern of one Connections tab; `routePaths.connections` alone redirects to AI models. */
export const connectionsTabPattern = '/connections/:connectionsTab'

/** Search param that opens a tab's add form (Add secret, Add server) on arrival. */
export const connectionsAddFormParam = 'add'

/**
 * Builds the URL of a Connections tab.
 *
 * @param tab - Which tab to open (ConnectionsTab)
 * @param options.opensAddForm - Also unfold the tab's add form (boolean)
 * @returns The path, e.g. "/connections/secrets?add=1" (string)
 *
 * @example
 * connectionsTabPath('models') // "/connections/models"
 * connectionsTabPath('secrets', { opensAddForm: true }) // "/connections/secrets?add=1"
 */
export function connectionsTabPath(tab: ConnectionsTab, { opensAddForm = false }: { opensAddForm?: boolean } = {}): string {
  const path = connectionsTabPattern.replace(':connectionsTab', tab)
  return opensAddForm ? `${path}?${connectionsAddFormParam}=1` : path
}

/**
 * Capabilities: what the agents can reach and use. One sidebar item over Connections, Plugins,
 * Skills and Knowledge, each still at its own address. This one only sends the person to the
 * tab they used last (see `src/lib/capabilities.ts`).
 */
export const capabilitiesPath = '/capabilities'

/** The Admin page of Graphrt Studio (owners only); it opens the overview. */
export const adminPath = '/admin'

/** Tabs of the Admin page of Graphrt Studio (owners only), each at its own address. */
export type AdminTab = 'overview' | 'members' | 'audit'

export const adminTabs: readonly AdminTab[] = ['overview', 'members', 'audit']

/** Route pattern of one Admin tab; `/admin` alone redirects to the overview. */
export const adminTabPattern = '/admin/:adminTab'

/** Search param of Runs that opens with a status filter (`failed`), e.g. from Admin. */
export const runsStatusParam = 'status'

/**
 * Builds the URL of an Admin tab.
 *
 * @example
 * adminTabPath('members') // "/admin/members"
 */
export function adminTabPath(tab: AdminTab): string {
  return adminTabPattern.replace(':adminTab', tab)
}

/** Runs with only the failed ones (the filter chip "Failed"). */
export const failedRunsPath = `${routePaths.runs}?${runsStatusParam}=failed`

/** Plugin detail for any plugin of the catalog or installed. */
export const pluginDetailPattern = '/plugins/:pluginName'

/**
 * Builds the URL of a plugin's detail page.
 *
 * @example
 * pluginDetailPath('whatsapp-web') // "/plugins/whatsapp-web"
 */
export function pluginDetailPath(pluginName: string): string {
  return pluginDetailPattern.replace(':pluginName', encodeURIComponent(pluginName))
}

/** A publisher's page: who publishes plugins in the marketplace and which ones (linked from a plugin page). */
export const publisherPattern = '/plugins/publisher/:publisherSlug'

/**
 * Builds the URL of a publisher's page.
 *
 * @example
 * publisherPath('acme') // "/plugins/publisher/acme"
 */
export function publisherPath(publisherSlug: string): string {
  return publisherPattern.replace(':publisherSlug', encodeURIComponent(publisherSlug))
}

/** Search param of a plugin's page that scrolls to a section on arrival (`settings`). */
export const pluginSectionParam = 'section'

/**
 * Builds the URL of a plugin's page scrolled to its settings ("Set up").
 *
 * @example
 * pluginSettingsPath('document-templates') // "/plugins/document-templates?section=settings"
 */
export function pluginSettingsPath(pluginName: string): string {
  return `${pluginDetailPath(pluginName)}?${pluginSectionParam}=settings`
}

/** "Import a project" (Home › Agents › Import): a Graphrt project folder becomes an agent. */
export const importProjectPath = '/new/import'

/** Record a browser task: do it once in a browser window, get an agent (New agent). */
export const recordBrowserPath = '/new/record'

/** The add / update wizard of a catalog skill. */
export const skillAddPattern = '/skills/add/:skillName'

/**
 * Builds the URL of the wizard that adds (or updates) a catalog skill.
 *
 * @example
 * skillAddPath('refund-policy') // "/skills/add/refund-policy"
 */
export function skillAddPath(skillName: string): string {
  return skillAddPattern.replace(':skillName', encodeURIComponent(skillName))
}

/** The wizard that changes a skill written in the app. */
export const skillEditPattern = '/skills/edit/:skillName'

/**
 * Builds the URL of the wizard that changes a skill written in the app.
 *
 * @example
 * skillEditPath('refund-policy') // "/skills/edit/refund-policy"
 */
export function skillEditPath(skillName: string): string {
  return skillEditPattern.replace(':skillName', encodeURIComponent(skillName))
}

/** Query parameter of "Create a skill": the agent whose notes the draft is written from. */
export const skillFromAgentParam = 'fromAgent'

/**
 * Builds the URL of "Create a skill" starting from what an agent learned.
 *
 * @example
 * skillFromNotesPath('maps-leads') // "/skills/new?fromAgent=maps-leads"
 */
export function skillFromNotesPath(agentId: string): string {
  return `${routePaths.skillCreate}?${skillFromAgentParam}=${encodeURIComponent(agentId)}`
}

/** The page of an installed skill. */
export const skillDetailPattern = '/skills/view/:skillName'

/**
 * Builds the URL of an installed skill's page.
 *
 * @example
 * skillDetailPath('refund-policy') // "/skills/view/refund-policy"
 */
export function skillDetailPath(skillName: string): string {
  return skillDetailPattern.replace(':skillName', encodeURIComponent(skillName))
}

/**
 * Screens that belong to one agent. App.tsx routes these patterns; `routePaths`
 * above holds the same screens for the sample agent ("maps-leads"), which is what
 * the browser preview and tests use.
 */
export const agentRoutePatterns = {
  builder: '/agents/:agentId/steps', // 04
  connectWhatsApp: '/agents/:agentId/connect-whatsapp', // 05
  testRun: '/agents/:agentId/test', // 06, optional ?runId= to reopen a run
  runResult: '/agents/:agentId/test-result', // 07, ?runId= of the finished run
  scheduleAgent: '/agents/:agentId/schedule', // 08
  versionHistory: '/agents/:agentId/history', // 24
  agentTests: '/agents/:agentId/tests', // 71
  agentReleases: '/agents/:agentId/releases', // 72
  learned: '/agents/:agentId/learned', // 70
  putOnline: '/agents/:agentId/online', // 57-64
  ownServer: '/agents/:agentId/own-server', // 67
} as const

export type AgentRouteKey = keyof typeof agentRoutePatterns

/**
 * Search param of the builder (04) holding a change request to prefill in its chat box, for
 * example from "Ask the builder to fix this step". The builder reads it once and removes it,
 * so a refresh does not prefill again. It is never sent on its own: the user presses Send.
 *
 * @example
 * agentPath('builder', agent.id, { [builderAskParam]: 'Please fix the "Send" step.' })
 */
export const builderAskParam = 'ask'

/**
 * Search param of the builder (04) naming the tab to open first (`nodes`, `steps`, `runs` or
 * `source`). "Start from scratch" opens the Nodes tab, where an agent is built by hand.
 *
 * @example
 * agentPath('builder', agent.id, { [builderTabParam]: 'nodes' })
 */
export const builderTabParam = 'tab'

/**
 * Search param of the builder (04) naming a step to show first: the Nodes tab selects it and
 * brings it into view. Used by "Open the step on the canvas" in the source card of a figure.
 *
 * @example
 * agentPath('builder', agent.id, { [builderTabParam]: 'nodes', [builderNodeParam]: 'totals' })
 */
export const builderNodeParam = 'node'

/** Agent id used by the sample data when no real agent exists (browser preview, tests). */
export const sampleAgentId = 'maps-leads'

/**
 * Builds the URL of an agent screen.
 *
 * @example
 * agentPath('testRun', agent.id, { runId: run.id }) // "/agents/abc/test?runId=r1"
 */
export function agentPath(routeKey: AgentRouteKey, agentId: string, query?: Record<string, string>): string {
  const path = agentRoutePatterns[routeKey].replace(':agentId', encodeURIComponent(agentId))
  const queryString = query ? new URLSearchParams(query).toString() : ''
  return queryString ? `${path}?${queryString}` : path
}

/**
 * Chatbot setup (14) of one chatbot. `routePaths.chatbotSetup` alone opens the sample chatbot,
 * which only exists in the browser preview.
 *
 * @example
 * chatbotSetupPath(agent.id) // "/agents/catering-assistant?agentId=abc"
 */
export function chatbotSetupPath(agentId: string): string {
  return `${routePaths.chatbotSetup}?${new URLSearchParams({ agentId })}`
}

/**
 * Where an agent opens, right after it is built (03) and from the sidebar: a chatbot opens
 * its setup (persona, knowledge, channels and "Try it"), every other kind opens the builder (04).
 *
 * @example
 * agentOpenPath(agent.id, 'chatbot') // "/agents/catering-assistant?agentId=abc"
 * agentOpenPath(agent.id, 'task') // "/agents/abc/steps"
 */
export function agentOpenPath(agentId: string, kind: AgentKind): string {
  return kind === 'chatbot' ? chatbotSetupPath(agentId) : agentPath('builder', agentId)
}

/**
 * Review a run (19) for one paused run. `routePaths.batchApproval` without `runId` opens the
 * latest run waiting for an answer.
 *
 * @example
 * runReviewPath(run.id) // "/runs/review?runId=r1"
 */
export function runReviewPath(runId: string): string {
  return `${routePaths.batchApproval}?${new URLSearchParams({ runId }).toString()}`
}

/** Knowledge detail (18) for any knowledge base; `routePaths.knowledgeDetail` is the sample one. */
export const knowledgeDetailPattern = '/knowledge/:knowledgeBaseId'

/** Knowledge base id used by the sample data (browser preview, tests). */
export const sampleKnowledgeBaseId = 'menu-and-prices'

/**
 * Builds the URL of a knowledge base's detail screen.
 *
 * @example
 * knowledgeDetailPath('kb_123') // "/knowledge/kb_123"
 */
export function knowledgeDetailPath(knowledgeBaseId: string): string {
  return knowledgeDetailPattern.replace(':knowledgeBaseId', encodeURIComponent(knowledgeBaseId))
}

/**
 * The route pattern of every screen App.tsx draws, in its order. "Report a problem" names the
 * screen by one of these (`/agents/:agentId/steps`), never by its address, so the ids and names
 * in an address stay on this computer. A test keeps the list equal to App.tsx's routes.
 */
export const screenPatterns: readonly string[] = [
  routePaths.welcome,
  routePaths.newAgent,
  routePaths.describeAgent,
  importProjectPath,
  recordBrowserPath,
  routePaths.generating,
  agentRoutePatterns.builder,
  agentRoutePatterns.connectWhatsApp,
  agentRoutePatterns.testRun,
  agentRoutePatterns.runResult,
  agentRoutePatterns.scheduleAgent,
  routePaths.home,
  routePaths.scheduler,
  routePaths.chain,
  routePaths.agentAsStep,
  routePaths.team,
  routePaths.chatbotSetup,
  routePaths.inbox,
  routePaths.chatDetail,
  routePaths.knowledge,
  knowledgeDetailPattern,
  routePaths.batchApproval,
  routePaths.runs,
  capabilitiesPath,
  routePaths.connections,
  connectionsTabPattern,
  adminPath,
  adminTabPattern,
  routePaths.settings,
  routePaths.errorStates,
  agentRoutePatterns.versionHistory,
  agentRoutePatterns.agentTests,
  agentRoutePatterns.agentReleases,
  routePaths.menuBar,
  routePaths.plugins,
  pluginDetailPattern,
  publisherPattern,
  routePaths.skills,
  routePaths.skillCreate,
  skillAddPattern,
  skillEditPattern,
  skillDetailPattern,
  agentRoutePatterns.learned,
  agentRoutePatterns.putOnline,
  agentRoutePatterns.ownServer,
  routePaths.screenIndex,
]
