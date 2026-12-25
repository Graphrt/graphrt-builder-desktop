import { useId, useMemo, useState, type KeyboardEvent, type ReactNode } from 'react'
import { Link } from 'react-router-dom'
import type { Agent } from '@/api/types'
import { Icon, Skeleton, VisuallyHidden, joinClassNames, type StatusDotTone } from '@/components/ui'
import { useAgents } from '@/hooks/useAgents'
import { dateLocaleTag } from '@/i18n/format'
import { useT } from '@/i18n'
import { getKindLabel, getStatusDotTone } from '@/lib/agentDisplay'
import { formatTimeAgo } from '@/lib/relativeTime'
import { agentOpenPath, routePaths } from '@/routes'
import {
  agentSearchThreshold,
  buildSidebarEntries,
  filterSidebarEntries,
  formatShortAge,
  sidebarRowLimit,
  splitForMiddleTruncation,
  type GroupMember,
  type SidebarEntry,
} from './sidebarAgents'

/** Rows are 31 px; 40 px under 768 px wide and on touch screens, where a finger needs the room. */
export const sidebarRowSizeClassNames = 'min-h-[31px] max-md:min-h-10 pointer-coarse:min-h-10'

const rowBase = joinClassNames(
  'group/row box-border flex w-full items-center gap-2 rounded-lg px-2.5 text-[13px] no-underline outline-offset-[-2px] focus-visible:outline-2 focus-visible:outline-brand',
  sidebarRowSizeClassNames,
)

function rowClassNames(isActive: boolean): string {
  return joinClassNames(rowBase, isActive ? 'bg-selected font-semibold !text-ink' : '!text-ink-2 hover:bg-selected/60')
}

/**
 * A name that is cut in the middle when it does not fit, so its start and its end both show.
 * A screen reader gets the whole name once (the two visible parts are hidden from it, as a
 * browser may read them as two words).
 */
function MiddleTruncatedName({ name }: { name: string }) {
  const { head, tail } = splitForMiddleTruncation(name)
  if (!tail) return <span className="min-w-0 flex-1 truncate">{name}</span>
  return (
    <>
      <span aria-hidden="true" className="flex min-w-0 flex-1 whitespace-nowrap">
        <span className="min-w-0 truncate">{head}</span>
        <span className="shrink-0">{tail}</span>
      </span>
      <VisuallyHidden>{name}</VisuallyHidden>
    </>
  )
}

/** "12m": how long ago the agent changed, the full time in its tooltip. */
function ChangedAge({ isoTime }: { isoTime: string }) {
  const t = useT().shell.nav
  const short = formatShortAge(isoTime, dateLocaleTag(), t.justNow)
  if (!short) return null
  return (
    <time dateTime={isoTime} title={t.changedAgo(formatTimeAgo(isoTime))} aria-hidden="true" className="ml-auto shrink-0 pl-1 text-[11px] font-normal tabular-nums text-muted">
      {short}
    </time>
  )
}

/**
 * Agent dots differ by shape as well as colour, as two greens are hard to tell apart (dark theme
 * most of all), by the meaning of {@link getStatusDotTone}: running (`ok`) a filled dot, ready but
 * not running (`brand`, draft or tested) a hollow ring, off (`paused`) grey, a problem (`danger`) red.
 */
const agentDotClassNames: Record<StatusDotTone, string> = {
  ok: 'bg-ok',
  brand: 'border-[1.5px] border-solid border-teal bg-transparent',
  paused: 'bg-faint',
  amber: 'bg-amber',
  danger: 'bg-danger',
}

/** The status dot with its word next to it for screen readers and in its tooltip. */
function AgentStatusDot({ agent }: { agent: Agent }) {
  const label = useT().shell.nav.agentStatus[agent.status]
  const tone = getStatusDotTone(agent.status)
  return (
    <span title={label} className="flex shrink-0 items-center">
      <span aria-hidden="true" data-tone={tone} className={joinClassNames('box-border inline-block size-2 shrink-0 rounded-full', agentDotClassNames[tone])} />
    </span>
  )
}

interface AgentRowProps {
  agent: Agent
  isActive: boolean
  /** Text shown instead of the full name (a group member's suffix). */
  shownName?: ReactNode
  compact?: boolean
}

function AgentRow({ agent, isActive, shownName, compact = false }: AgentRowProps) {
  const t = useT().shell.nav
  const kindLabel = getKindLabel(agent.kind)
  const statusLabel = t.agentStatus[agent.status]
  return (
    <Link
      to={agentOpenPath(agent.id, agent.kind)}
      aria-current={isActive ? 'page' : undefined}
      title={agent.name}
      className={joinClassNames(rowClassNames(isActive), compact && 'text-[12.5px]')}
    >
      <AgentStatusDot agent={agent} />
      {shownName ?? <MiddleTruncatedName name={agent.name} />}
      {shownName !== undefined && <VisuallyHidden>{agent.name}</VisuallyHidden>}
      <VisuallyHidden>, {statusLabel}</VisuallyHidden>
      {kindLabel && <span className="shrink-0 text-[11px] font-normal text-muted">{kindLabel}</span>}
      <ChangedAge isoTime={agent.updatedAt} />
    </Link>
  )
}

interface AgentGroupProps {
  label: string
  members: GroupMember[]
  activeAgentId?: string
  isOpen: boolean
  onToggle: () => void
}

/** Copies of one agent: one row with how many, opening onto what sets each copy apart. */
function AgentGroup({ label, members, activeAgentId, isOpen, onToggle }: AgentGroupProps) {
  const t = useT().shell.nav
  const listId = useId()
  const newest = members[0].agent
  const holdsActive = members.some((member) => member.agent.id === activeAgentId)
  return (
    <li>
      <button
        type="button"
        aria-expanded={isOpen}
        aria-controls={listId}
        aria-label={t.groupLabel(label, members.length)}
        title={label}
        onClick={onToggle}
        className={joinClassNames(
          rowBase,
          'cursor-pointer border-0 bg-transparent text-left font-[inherit]',
          holdsActive && !isOpen ? 'bg-selected font-semibold !text-ink' : '!text-ink-2 hover:bg-selected/60',
        )}
      >
        <AgentStatusDot agent={newest} />
        <MiddleTruncatedName name={label} />
        <span className="box-border shrink-0 rounded-full border border-solid border-line-strong bg-surface px-1.5 text-[11px] leading-4 font-medium text-ink-2 tabular-nums">{members.length}</span>
        <Icon name="chevronRight" size={13} className={joinClassNames('shrink-0 text-muted transition-transform motion-reduce:transition-none', isOpen && 'rotate-90')} />
      </button>
      {isOpen && (
        <ul id={listId} className="m-0 mb-1 ml-3.5 flex list-none flex-col gap-px border-0 border-l border-solid border-line p-0 pl-1.5">
          {members.map((member) => (
            <li key={member.agent.id}>
              <AgentRow
                agent={member.agent}
                isActive={member.agent.id === activeAgentId}
                compact
                shownName={<span className="min-w-0 flex-1 truncate" aria-hidden="true">{member.part ?? t.mainCopy}</span>}
              />
            </li>
          ))}
        </ul>
      )}
    </li>
  )
}

/** Three grey rows in the shape of agent links while the list loads. */
function SidebarAgentsSkeleton({ label }: { label: string }) {
  return (
    <div className="flex flex-col gap-3 px-2.5 py-2">
      {[0, 1, 2].map((row) => (
        <div key={row} className="flex items-center gap-2">
          <Skeleton tone="accent" className="size-2 rounded-full" />
          <Skeleton className="h-4 w-3/4" />
        </div>
      ))}
      <VisuallyHidden>{label}</VisuallyHidden>
    </div>
  )
}

export function SidebarAgentsHeading({ count }: { count?: number }) {
  const t = useT().shell.nav
  return (
    <span className="flex shrink-0 items-center gap-1.5 px-2.5 pb-1 text-[12px] font-medium text-muted">
      {t.agents}
      {count !== undefined && <span className="font-normal tabular-nums">{count}</span>}
    </span>
  )
}

/** A quiet line in place of the list. */
export function SidebarAgentsNote({ children }: { children: ReactNode }) {
  return <span className="block px-2.5 py-2 text-[13px] leading-normal text-muted">{children}</span>
}

function SearchField({ value, onChange }: { value: string; onChange: (value: string) => void }) {
  const t = useT().shell.nav
  function onKeyDown(event: KeyboardEvent<HTMLInputElement>) {
    if (event.key === 'Escape' && value.length > 0) {
      event.preventDefault()
      event.stopPropagation()
      onChange('')
    }
  }
  return (
    <label className="mx-1 mb-1.5 box-border flex h-8 shrink-0 items-center gap-2 rounded-lg border border-solid border-line-strong bg-surface px-2.5 text-muted focus-within:border-brand max-md:h-10 pointer-coarse:h-10">
      <Icon name="search" size={14} className="shrink-0" />
      <input
        type="search"
        aria-label={t.findAgent}
        placeholder={t.findAgent}
        value={value}
        onChange={(event) => onChange(event.target.value)}
        onKeyDown={onKeyDown}
        className="min-w-0 flex-1 border-0 bg-transparent p-0 text-[13px] text-ink outline-none placeholder:text-muted"
      />
    </label>
  )
}

function entryKey(entry: SidebarEntry): string {
  return entry.kind === 'agent' ? entry.agent.id : `group:${entry.key}`
}

/**
 * Every agent from the backend, newest change first, copies of one agent folded into a group,
 * a search field from {@link agentSearchThreshold} agents on and a link to Home past
 * {@link sidebarRowLimit} rows. Scrolls on its own between the fixed top and bottom of the sidebar.
 */
export function SidebarAgentList({ activeAgentId }: { activeAgentId?: string }) {
  const t = useT().shell.nav
  const { data: agents, error } = useAgents()
  const [query, setQuery] = useState('')
  // Groups the person opened or closed; the others follow whether they hold the open agent.
  const [toggledGroups, setToggledGroups] = useState<Record<string, boolean>>({})
  const entries = useMemo(() => buildSidebarEntries(agents ?? []), [agents])

  if (error) return <Section><SidebarAgentsHeading /><SidebarAgentsNote>{t.couldNotLoadAgents}</SidebarAgentsNote></Section>
  if (!agents) return <Section><SidebarAgentsHeading /><SidebarAgentsSkeleton label={t.loadingAgents} /></Section>
  if (agents.length === 0) return <Section><SidebarAgentsHeading count={0} /><SidebarAgentsNote>{t.noAgentsYet}</SidebarAgentsNote></Section>

  const isSearching = query.trim().length > 0
  const shown = filterSidebarEntries(entries, query)
  const visible = shown.slice(0, sidebarRowLimit)

  function isGroupOpen(entry: Extract<SidebarEntry, { kind: 'group' }>): boolean {
    if (isSearching) return true
    const toggled = toggledGroups[entry.key]
    if (toggled !== undefined) return toggled
    return entry.members.some((member) => member.agent.id === activeAgentId)
  }

  return (
    <Section>
      <SidebarAgentsHeading count={agents.length} />
      {agents.length > agentSearchThreshold && <SearchField value={query} onChange={setQuery} />}
      <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain px-0.5 pb-2 max-md:max-h-[45vh] md:[scrollbar-width:thin]">
        {visible.length === 0 ? (
          <SidebarAgentsNote>{t.noAgentMatches(query.trim())}</SidebarAgentsNote>
        ) : (
          <ul className="m-0 flex list-none flex-col gap-px p-0">
            {visible.map((entry) =>
              entry.kind === 'agent' ? (
                <li key={entryKey(entry)}>
                  <AgentRow agent={entry.agent} isActive={entry.agent.id === activeAgentId} />
                </li>
              ) : (
                <AgentGroup
                  key={entryKey(entry)}
                  label={entry.label}
                  members={entry.members}
                  activeAgentId={activeAgentId}
                  isOpen={isGroupOpen(entry)}
                  onToggle={() => setToggledGroups((before) => ({ ...before, [entry.key]: !isGroupOpen(entry) }))}
                />
              ),
            )}
          </ul>
        )}
        {shown.length > sidebarRowLimit && (
          <Link to={routePaths.home} className={joinClassNames(rowBase, 'mt-1 font-medium !text-brand hover:bg-selected/60')}>
            {t.seeAllAgents(agents.length)}
            <Icon name="arrowRight" size={13} className="ml-auto shrink-0" />
          </Link>
        )}
      </div>
    </Section>
  )
}

/** The middle part of the sidebar: takes the height left between the top and the bottom. */
export function Section({ children }: { children: ReactNode }) {
  return <div className="flex min-h-0 flex-1 flex-col px-2 pt-3">{children}</div>
}
