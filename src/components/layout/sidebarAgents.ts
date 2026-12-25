import type { Agent } from '@/api/types'

/**
 * How the sidebar orders, groups and searches the agents. Pure functions, so the rules can be
 * tested without rendering.
 *
 * Copies of one agent: Import never adds a suffix of its own (the agent takes the name of the
 * project's main workflow) and the app has no Duplicate, so copies get their suffix from the person
 * who keeps the older import around: `catalystlabs-blog-write-v9-old`, `report-old`, `Report (2)`,
 * `Report copy 2`, `report-2026-12-24`, `report-3`. Agents whose names are equal once such a suffix
 * is taken off are copies of one another. Names that only start alike (`blog-write` and
 * `blog-research`) are not.
 */

/** More agents than this get a search field. */
export const agentSearchThreshold = 8

/** A group needs at least this many agents; fewer stay single rows. */
export const minimumGroupSize = 3

/** The sidebar shows this many rows, then a link to the full list. */
export const sidebarRowLimit = 30

const separator = '[\\s_-]+'

/**
 * Copy suffixes, tried in this order (the first that matches wins). Dates come before the short
 * number so `-2026-12-24` is not read as `-24`.
 */
const copySuffixPatterns: RegExp[] = [
  // -old, -v9-old, " lama"
  new RegExp(`${separator}(?:v\\d+${separator})?(?:old|lama)$`, 'i'),
  // -v2
  new RegExp(`${separator}v\\d+$`, 'i'),
  // (copy), (copy 2)
  /\s*\((?:copy|salinan)(?:\s*\d+)?\)$/i,
  // copy, copy 2, -copy-2
  new RegExp(`${separator}(?:copy|salinan)(?:${separator}?\\d+)?$`, 'i'),
  // (2)
  /\s*\(\d+\)$/,
  // 2026-12-24, 20261224, 2026-12-24 10.15
  new RegExp(`${separator}\\d{4}[-_.]?\\d{2}[-_.]?\\d{2}(?:[T\\s_-]+\\d{2}[:.-]?\\d{2}(?:[:.-]?\\d{2})?)?$`, 'i'),
  // -2, " 3" (short numbers only: a year or a long id is part of the name)
  new RegExp(`${separator}\\d{1,3}$`),
]

export interface CopyName {
  /** The name without its copy suffix, as written. */
  base: string
  /** `base` compared loosely: lower case, `-`, `_` and spaces alike. */
  key: string
  /** The suffix without its leading separator (`v9-old`, `(2)`), or null for a name without one. */
  suffix: string | null
}

function groupKey(text: string): string {
  return text.toLowerCase().replace(/[\s_-]+/g, ' ').trim()
}

/**
 * Splits a copy suffix off an agent name.
 *
 * @param name - Agent name (string)
 * @returns The base, its comparison key, and the suffix or null (CopyName)
 */
export function splitCopySuffix(name: string): CopyName {
  const trimmed = name.trim()
  for (const pattern of copySuffixPatterns) {
    const match = pattern.exec(trimmed)
    if (!match || match.index === 0) continue
    const base = trimmed.slice(0, match.index).trim()
    if (base.length === 0) continue
    const suffix = match[0].replace(/^[\s_-]+/, '')
    return { base, key: groupKey(base), suffix }
  }
  return { base: trimmed, key: groupKey(trimmed), suffix: null }
}

export interface GroupMember {
  agent: Agent
  /** What sets this agent apart in its group: its copy suffix, or null for the one without. */
  part: string | null
}

export type SidebarEntry =
  | { kind: 'agent'; agent: Agent }
  | {
      kind: 'group'
      key: string
      /** The name of the member without a suffix, else the shared base. */
      label: string
      /** Most recently changed first. */
      members: GroupMember[]
    }

function updatedTime(agent: Agent): number {
  const time = Date.parse(agent.updatedAt)
  return Number.isNaN(time) ? 0 : time
}

/**
 * Agents ordered by their last change, newest first (by name when two changed at the same time).
 *
 * @param agents - Agents in any order (Agent[])
 * @returns A new, sorted array (Agent[])
 */
export function sortByLastChange(agents: readonly Agent[]): Agent[] {
  return [...agents].sort((a, b) => updatedTime(b) - updatedTime(a) || a.name.localeCompare(b.name))
}

/**
 * The rows of the sidebar list: agents newest first, copies of one agent folded into a group
 * that sits where its newest member would.
 *
 * @param agents - Every agent (Agent[])
 * @returns Single agents and groups in display order (SidebarEntry[])
 */
export function buildSidebarEntries(agents: readonly Agent[]): SidebarEntry[] {
  const sorted = sortByLastChange(agents)
  const names = new Map(sorted.map((agent) => [agent.id, splitCopySuffix(agent.name)]))
  const membersByKey = new Map<string, Agent[]>()
  for (const agent of sorted) {
    const key = names.get(agent.id)?.key ?? ''
    membersByKey.set(key, [...(membersByKey.get(key) ?? []), agent])
  }

  const entries: SidebarEntry[] = []
  const placedGroups = new Set<string>()
  for (const agent of sorted) {
    const copyName = names.get(agent.id)
    const members = copyName ? (membersByKey.get(copyName.key) ?? []) : []
    if (!copyName || members.length < minimumGroupSize) {
      entries.push({ kind: 'agent', agent })
      continue
    }
    if (placedGroups.has(copyName.key)) continue
    placedGroups.add(copyName.key)
    const unsuffixed = members.find((member) => names.get(member.id)?.suffix === null)
    entries.push({
      kind: 'group',
      key: copyName.key,
      label: unsuffixed?.name.trim() ?? copyName.base,
      members: members.map((member) => ({ agent: member, part: names.get(member.id)?.suffix ?? null })),
    })
  }
  return entries
}

/**
 * The entries whose full agent name contains `query` (any case). A group keeps only its matching
 * members and is dropped when none match.
 *
 * @param entries - From {@link buildSidebarEntries} (SidebarEntry[])
 * @param query - What the person typed (string)
 * @returns The matching entries, all of them for an empty query (SidebarEntry[])
 */
export function filterSidebarEntries(entries: readonly SidebarEntry[], query: string): SidebarEntry[] {
  const needle = query.trim().toLowerCase()
  if (needle.length === 0) return [...entries]
  const matches = (agent: Agent) => agent.name.toLowerCase().includes(needle)
  const kept: SidebarEntry[] = []
  for (const entry of entries) {
    if (entry.kind === 'agent') {
      if (matches(entry.agent)) kept.push(entry)
      continue
    }
    const members = entry.members.filter((member) => matches(member.agent))
    if (members.length > 0) kept.push({ ...entry, members })
  }
  return kept
}

/**
 * Splits a long name so the start can be cut with an ellipsis while the end stays visible:
 * `catalystlabs-blog-wr…-v10-old`. Short names come back whole as `head`.
 *
 * @param name - The full name (string)
 * @param tailLength - Characters kept at the end (number)
 * @returns `head` (may be cut by CSS) and `tail` (always shown) (object)
 */
export function splitForMiddleTruncation(name: string, tailLength = 10): { head: string; tail: string } {
  if (name.length <= tailLength * 2 + 4) return { head: name, tail: '' }
  return { head: name.slice(0, -tailLength), tail: name.slice(-tailLength) }
}

const minuteMs = 60_000
const hourMs = 60 * minuteMs
const dayMs = 24 * hourMs

/**
 * A short age for the right of a row: `now`, `12m`, `5h`, `3d`, then a date (`20 Dec`).
 *
 * @param isoTime - RFC 3339 time (string)
 * @param localeTag - BCP 47 tag of the current language (string)
 * @param nowWord - The word for less than a minute (string)
 * @param now - Current time in ms, for tests (number)
 * @returns The text, or an empty string for a time that does not parse (string)
 */
export function formatShortAge(isoTime: string, localeTag: string, nowWord: string, now: number = Date.now()): string {
  const time = Date.parse(isoTime)
  if (Number.isNaN(time)) return ''
  const elapsed = Math.max(0, now - time)
  const unit = (value: number, name: 'minute' | 'hour' | 'day') =>
    new Intl.NumberFormat(localeTag, { style: 'unit', unit: name, unitDisplay: 'narrow' }).format(value)
  if (elapsed < minuteMs) return nowWord
  if (elapsed < hourMs) return unit(Math.floor(elapsed / minuteMs), 'minute')
  if (elapsed < dayMs) return unit(Math.floor(elapsed / hourMs), 'hour')
  if (elapsed < 7 * dayMs) return unit(Math.floor(elapsed / dayMs), 'day')
  return new Date(time).toLocaleDateString(localeTag, { day: 'numeric', month: 'short' })
}
