import { Link, useLocation } from 'react-router-dom'
import { NotificationBell } from '@/components/notifications/NotificationBell'
import { Icon, LogoLockup, StatusDot, VisuallyHidden, joinClassNames, type IconName } from '@/components/ui'
import { hasRealBackend } from '@/api/client'
import { hostCan } from '@/host'
import { useConversationCounts } from '@/hooks/useConversations'
import { useWaitingRuns } from '@/hooks/useWaitingApprovals'
import { usePluginUpdateData } from '@/hooks/usePluginUpdates'
import { useRunnerStatus, type RunnerStatusFacts } from '@/hooks/useRunnerStatus'
import { getProviderName } from '@/lib/agentDisplay'
import { isCapabilityKey } from '@/lib/capabilities'
import { adminTabPath, agentPath, capabilitiesPath, connectionsTabPath, routePaths } from '@/routes'
import { useAdminAccess } from '@/hooks/useAdminAccess'
import { useCanChange } from '@/hooks/useCanChange'
import { Section, SidebarAgentList, SidebarAgentsHeading, SidebarAgentsNote } from './SidebarAgentList'
import { SidebarTeams } from './SidebarTeams'
import { ReportProblem } from '@/components/ReportProblem'
import { messages, useT } from '@/i18n'

export type MainNavKey = 'home' | 'inbox' | 'runs' | 'schedule' | 'knowledge' | 'skills' | 'plugins' | 'connections' | 'settings' | 'admin'

/**
 * What the "Agents" section of the sidebar shows:
 * - empty: no agents to list (the sidebar's own tests)
 * - draft: one highlighted agent being built or tested (03 to 08)
 * - list: all agents, optionally with one marked current (09 onward)
 */
export type SidebarAgentsState =
  | { kind: 'empty' }
  | { kind: 'draft'; name: string; status: string; statusTone?: 'brand' | 'amber' | 'danger'; agentId?: string }
  | { kind: 'list'; activeAgentId?: string }

export interface SidebarProps {
  activeNav?: MainNavKey
  agents?: SidebarAgentsState
  /**
   * Second line of the runner card in the browser preview, e.g. "Online · OpenAI connected".
   * Ignored in the desktop app, where the line comes from the default model and the schedules.
   */
  runnerStatus?: string
  /** Shown next to Inbox until the live number of chats waiting for you has loaded. */
  inboxCount?: number
}

type PrimaryNavKey = 'home' | 'inbox' | 'runs' | 'schedule' | 'capabilities'

const primaryNavItems: Array<{ key: PrimaryNavKey; path: string; icon: IconName }> = [
  { key: 'home', path: routePaths.home, icon: 'home' },
  { key: 'inbox', path: routePaths.inbox, icon: 'inbox' },
  { key: 'runs', path: routePaths.runs, icon: 'activity' },
  { key: 'schedule', path: routePaths.scheduler, icon: 'calendar' },
  { key: 'capabilities', path: capabilitiesPath, icon: 'puzzle' },
]

/** Schedules run on the person's computer and Studio's editor sleeps when idle. */
function isPrimaryNavItemShown(key: PrimaryNavKey): boolean {
  if (key === 'schedule') return hostCan('backgroundRunner')
  return true
}

/** New agent: 36 px (40 px on touch and narrow screens), never squeezed by a long agent list. */
const newAgentClassNames = 'box-border flex h-9 shrink-0 items-center justify-center gap-2 rounded-[10px] bg-ink text-[14px] font-medium max-md:h-10 pointer-coarse:h-10'

const navLinkBase = joinClassNames(
  'group box-border flex items-center justify-between gap-2 rounded-lg px-2.5 no-underline outline-offset-[-2px] focus-visible:outline-2 focus-visible:outline-brand',
  // 32 px rows; 40 px under 768 px wide and on touch screens.
  'h-8 max-md:h-10 pointer-coarse:h-10',
)

function navLinkClassNames(isActive: boolean) {
  return joinClassNames(navLinkBase, isActive ? 'bg-selected font-semibold !text-ink' : 'font-medium !text-ink-2 hover:bg-selected/60')
}

/**
 * Icon and label of a sidebar item. The icon is decorative (the label names the link); it is
 * muted until the item is hovered or current.
 */
function NavLabel({ icon, label, isActive }: { icon: IconName; label: string; isActive: boolean }) {
  return (
    <span className="flex min-w-0 items-center gap-2.5">
      <Icon name={icon} size={17} strokeWidth={1.75} className={joinClassNames('shrink-0', isActive ? 'text-ink' : 'text-muted group-hover:text-ink-2')} />
      <span className="truncate">{label}</span>
    </span>
  )
}

const sidebarStatusToneClassNames: Record<'brand' | 'amber' | 'danger', string> = {
  brand: 'text-brand-strong',
  amber: 'font-medium text-amber-strong',
  danger: 'font-medium text-danger',
}

function SidebarAgentsSection({ agents }: { agents: SidebarAgentsState }) {
  const t = useT().shell.nav
  if (agents.kind === 'empty') {
    return (
      <Section>
        <SidebarAgentsHeading count={0} />
        <SidebarAgentsNote>{t.noAgentsYet}</SidebarAgentsNote>
      </Section>
    )
  }
  if (agents.kind === 'draft') {
    return (
      <Section>
        <SidebarAgentsHeading />
        <Link
          to={agents.agentId ? agentPath('builder', agents.agentId) : routePaths.home}
          className="mx-0.5 flex shrink-0 flex-col gap-0.5 rounded-[10px] bg-brand-soft px-3 py-2.5 no-underline !text-ink outline-offset-[-2px] focus-visible:outline-2 focus-visible:outline-brand"
        >
          <span className="break-words font-semibold">{agents.name}</span>
          <span className={joinClassNames('text-[12px]', sidebarStatusToneClassNames[agents.statusTone ?? 'brand'])}>{agents.status}</span>
        </Link>
      </Section>
    )
  }
  return <SidebarAgentList activeAgentId={agents.activeAgentId} />
}

/**
 * "DeepSeek connected · 2 agents scheduled". The scheduled part is left out when nothing is scheduled.
 *
 * @param facts - Default model and scheduled agent count (RunnerStatusFacts)
 * @returns The line, or null when no model is connected (string | null)
 */
export function describeConnectedRunner(facts: RunnerStatusFacts): string | null {
  if (!facts.defaultModel) return null
  const t = messages().shell.nav
  const providerLine = t.providerConnected(getProviderName(facts.defaultModel.provider))
  if (facts.scheduledAgentCount === 0) return providerLine
  return `${providerLine} · ${t.agentsScheduled(facts.scheduledAgentCount)}`
}

type RunnerLine = { kind: 'text'; text: string } | { kind: 'noModel' }

/** What the runner row says in the desktop app and Studio: the real default model and schedules. */
function useRealRunnerLine(): RunnerLine {
  const t = useT().shell.nav
  const location = useLocation()
  const { data: facts, error } = useRunnerStatus(location.pathname)
  if (!facts) return { kind: 'text', text: error ? t.couldNotCheckRunner : t.checking }
  const connectedLine = describeConnectedRunner(facts)
  return connectedLine ? { kind: 'text', text: connectedLine } : { kind: 'noModel' }
}

/**
 * One line for where agents run and what it is connected to: "● Team server · OpenAI connected".
 * With no model connected the warning gets its own amber line with the link to add one.
 */
function RunnerStatusRow({ line }: { line: RunnerLine }) {
  const t = useT().shell.nav
  const onComputer = hostCan('backgroundRunner')
  const place = onComputer ? t.runnerShortComputer : t.runnerShortTeamServer
  const placeInFull = onComputer ? t.runnerOnThisComputer : t.runnerOnTeamServer
  return (
    <div className="flex flex-col gap-1">
      <div title={line.kind === 'text' ? `${placeInFull} · ${line.text}` : placeInFull} className="flex min-w-0 items-center gap-2 px-2.5 py-1 text-[12px] text-muted">
        <StatusDot tone="ok" />
        <span className="shrink-0 font-medium text-ink-2">
          <span aria-hidden="true">{place}</span>
          <VisuallyHidden>{placeInFull}</VisuallyHidden>
        </span>
        {line.kind === 'text' && (
          <>
            <span aria-hidden="true" className="shrink-0">
              ·
            </span>
            <span className="min-w-0 truncate">{line.text}</span>
          </>
        )}
      </div>
      {line.kind === 'noModel' && (
        <p className="m-0 flex items-start gap-1.5 rounded-lg bg-amber-soft px-2.5 py-1.5 text-[12px] leading-snug text-amber-strong">
          <Icon name="alert" size={14} className="mt-px shrink-0" />
          <span>
            {t.noModelConnected}{' '}
            <Link to={connectionsTabPath('models')} className="font-semibold !text-amber-strong underline underline-offset-2">
              {t.addOne}
            </Link>
          </span>
        </p>
      )}
    </div>
  )
}

function RealRunnerStatusRow() {
  return <RunnerStatusRow line={useRealRunnerLine()} />
}

/**
 * Number of plugin updates waiting, next to Plugins. Hidden from the link's accessible name
 * (it stays "Plugins") and described by its title instead.
 */
function PluginUpdateBadge() {
  const t = useT().shell.nav
  const { data: pluginUpdates } = usePluginUpdateData()
  const updateCount = pluginUpdates?.pendingUpdates.length ?? 0
  if (updateCount === 0) return null
  const description = t.pluginUpdatesAvailable(updateCount)
  return (
    <span
      aria-hidden="true"
      title={description}
      data-testid="plugin-update-badge"
      className="box-border flex h-5 min-w-5 items-center justify-center rounded-full bg-brand-soft px-1.5 text-[11px] font-semibold text-brand-strong"
    >
      {updateCount}
    </span>
  )
}

/** Admin, for owners of the team in Graphrt Studio; nobody else (and not the desktop app) gets the link. */
function AdminNavLink({ isActive }: { isActive: boolean }) {
  const t = useT().shell.nav
  const access = useAdminAccess()
  if (access.status !== 'owner') return null
  return (
    <Link to={adminTabPath('overview')} aria-current={isActive ? 'page' : undefined} className={navLinkClassNames(isActive)}>
      <NavLabel icon="user" label={t.admin} isActive={isActive} />
    </Link>
  )
}

/** Left navigation shared by every in-app screen. The Inbox badge is the live number of chats and runs waiting for you. */
export function Sidebar({ activeNav, agents = { kind: 'list' }, runnerStatus, inboxCount = 0 }: SidebarProps) {
  const t = useT().shell.nav
  const { data: conversationCounts } = useConversationCounts()
  const { runs: waitingRuns } = useWaitingRuns()
  // Inbox is the one place for everything that waits for you: chats and runs to approve.
  const waitingCount = (conversationCounts?.waitingForYou ?? inboxCount) + (waitingRuns?.length ?? 0)
  const { canChange, reason: cannotChangeReason } = useCanChange()
  return (
    <nav
      aria-label={t.main}
      className="box-border flex max-w-full flex-[1_1_232px] flex-col md:sticky md:top-0 md:h-screen md:max-w-[232px]"
    >
      <div className="flex shrink-0 flex-col gap-3 px-3 pb-1 pt-4">
        <div className="flex items-center justify-between gap-2">
          <Link to={routePaths.home} className="rounded-lg px-1.5 no-underline outline-offset-2 focus-visible:outline-2 focus-visible:outline-brand" aria-label={t.logoHome}>
            <LogoLockup />
          </Link>
          <NotificationBell />
        </div>
        {canChange ? (
          <Link
            to={routePaths.newAgent}
            className={joinClassNames(newAgentClassNames, 'no-underline !text-inverse hover:bg-ink-2 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-brand')}
          >
            <Icon name="plus" size={16} />
            {t.newAgent}
          </Link>
        ) : (
          <span role="link" aria-disabled="true" title={cannotChangeReason ?? undefined} className={joinClassNames(newAgentClassNames, 'cursor-not-allowed !text-inverse opacity-50')}>
            <Icon name="plus" size={16} />
            {t.newAgent}
          </span>
        )}
        <div className="flex flex-col gap-px">
          {primaryNavItems.filter((item) => isPrimaryNavItemShown(item.key)).map((item) => {
            // Connections, Plugins, Skills and Knowledge are the tabs of Capabilities.
            const isActive = item.key === 'capabilities' ? isCapabilityKey(activeNav) : activeNav === item.key
            return (
              <Link key={item.key} to={item.path} aria-current={isActive ? 'page' : undefined} className={navLinkClassNames(isActive)}>
                <NavLabel icon={item.icon} label={t[item.key]} isActive={isActive} />
                {item.key === 'capabilities' && <PluginUpdateBadge />}
                {item.key === 'inbox' && waitingCount > 0 && (
                  <span className="box-border flex h-5 min-w-5 items-center justify-center rounded-full bg-amber-soft px-1.5 text-[11px] font-semibold text-amber-strong">
                    {waitingCount}
                  </span>
                )}
              </Link>
            )
          })}
        </div>
      </div>
      <SidebarAgentsSection agents={agents} />
      <div className="flex shrink-0 flex-col gap-px border-0 border-t border-solid border-line px-2 pb-3 pt-2">
        {hasRealBackend() ? <RealRunnerStatusRow /> : <RunnerStatusRow line={{ kind: 'text', text: runnerStatus ?? t.previewRunnerStatus }} />}
        <AdminNavLink isActive={activeNav === 'admin'} />
        <ReportProblem appearance="nav" menuPlacement="above" />
        <Link to={routePaths.settings} aria-current={activeNav === 'settings' ? 'page' : undefined} className={navLinkClassNames(activeNav === 'settings')}>
          <NavLabel icon="settings" label={t.settings} isActive={activeNav === 'settings'} />
        </Link>
        <SidebarTeams />
      </div>
    </nav>
  )
}
