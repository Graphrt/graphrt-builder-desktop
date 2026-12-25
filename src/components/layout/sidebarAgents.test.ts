import type { Agent } from '@/api/types'
import { buildSidebarEntries, filterSidebarEntries, formatShortAge, sortByLastChange, splitCopySuffix, splitForMiddleTruncation, type SidebarEntry } from './sidebarAgents'

let nextMinute = 0

/** An agent changed `minutesAgo` before 2026-12-25 12:00 UTC (each call a minute older by default). */
function agent(name: string, minutesAgo: number = nextMinute++): Agent {
  return {
    id: `id-${name}`,
    name,
    kind: 'task',
    description: '',
    flowYaml: '',
    status: 'draft',
    currentVersion: 1,
    createdAt: '2026-12-01T00:00:00Z',
    updatedAt: new Date(Date.parse('2026-12-25T12:00:00Z') - minutesAgo * 60_000).toISOString(),
  }
}

function describeEntries(entries: SidebarEntry[]): string[] {
  return entries.map((entry) => (entry.kind === 'agent' ? entry.agent.name : `[${entry.label}: ${entry.members.map((member) => member.part ?? '-').join(', ')}]`))
}

describe('splitCopySuffix', () => {
  it.each([
    ['blog-write-v10-old', 'blog-write', 'v10-old'],
    ['blog-write-old', 'blog-write', 'old'],
    ['blog-write-v2', 'blog-write', 'v2'],
    ['Weekly report (2)', 'Weekly report', '(2)'],
    ['Weekly report (copy)', 'Weekly report', '(copy)'],
    ['Weekly report copy', 'Weekly report', 'copy'],
    ['Weekly report copy 3', 'Weekly report', 'copy 3'],
    ['weekly-report-copy-3', 'weekly-report', 'copy-3'],
    ['weekly-report-2026-12-24', 'weekly-report', '2026-12-24'],
    ['weekly report 20261224', 'weekly report', '20261224'],
    ['weekly-report-3', 'weekly-report', '3'],
    ['Laporan mingguan lama', 'Laporan mingguan', 'lama'],
  ])('reads %s as %s plus %s', (name, base, suffix) => {
    expect(splitCopySuffix(name)).toMatchObject({ base, suffix })
  })

  it.each(['blog-write', 'Report 2026', 'Gold', 'v2', 'Top-10000', 'Sales copywriter'])('leaves %s whole', (name) => {
    expect(splitCopySuffix(name)).toMatchObject({ base: name, suffix: null })
  })

  it('compares bases without case and with -, _ and spaces alike', () => {
    expect(splitCopySuffix('Blog_Write old').key).toBe(splitCopySuffix('blog-write-v3-old').key)
  })
})

describe('sortByLastChange', () => {
  it('puts the most recently changed agent first and orders ties by name', () => {
    const sorted = sortByLastChange([agent('b', 30), agent('c', 5), agent('a', 30)])
    expect(sorted.map((item) => item.name)).toEqual(['c', 'a', 'b'])
  })
})

describe('buildSidebarEntries', () => {
  it('groups three or more copies of one agent where the newest of them sits', () => {
    const entries = buildSidebarEntries([
      agent('daily-digest', 1),
      agent('blog-write', 2),
      agent('blog-write-v3-old', 3),
      agent('Support bot', 4),
      agent('blog-write-v2-old', 5),
      agent('blog-write-old', 6),
    ])
    expect(describeEntries(entries)).toEqual(['daily-digest', '[blog-write: -, v3-old, v2-old, old]', 'Support bot'])
  })

  it('keeps two copies as single rows', () => {
    const entries = buildSidebarEntries([agent('faq', 1), agent('faq-old', 2)])
    expect(describeEntries(entries)).toEqual(['faq', 'faq-old'])
  })

  it('does not group agents that only start alike', () => {
    const entries = buildSidebarEntries([agent('blog-write', 1), agent('blog-research', 2), agent('blog-review', 3), agent('blog', 4)])
    expect(entries.every((entry) => entry.kind === 'agent')).toBe(true)
  })

  it('names a group after the shared base when no copy is without a suffix', () => {
    const entries = buildSidebarEntries([agent('Report (3)', 1), agent('Report (2)', 2), agent('Report (1)', 3)])
    expect(describeEntries(entries)).toEqual(['[Report: (3), (2), (1)]'])
  })
})

describe('filterSidebarEntries', () => {
  const entries = buildSidebarEntries([agent('blog-write', 1), agent('blog-write-v2-old', 2), agent('blog-write-old', 3), agent('Support bot', 4)])

  it('keeps everything for an empty query', () => {
    expect(filterSidebarEntries(entries, '  ')).toHaveLength(2)
  })

  it('searches full names, also inside a group, without case', () => {
    expect(describeEntries(filterSidebarEntries(entries, 'V2'))).toEqual(['[blog-write: v2-old]'])
    expect(describeEntries(filterSidebarEntries(entries, 'support'))).toEqual(['Support bot'])
  })

  it('gives nothing when no name matches', () => {
    expect(filterSidebarEntries(entries, 'payroll')).toEqual([])
  })
})

describe('splitForMiddleTruncation', () => {
  it('keeps short names whole', () => {
    expect(splitForMiddleTruncation('Support bot')).toEqual({ head: 'Support bot', tail: '' })
  })

  it('keeps the end of a long name apart so it stays visible', () => {
    const { head, tail } = splitForMiddleTruncation('catalystlabs-blog-write-v10-old')
    expect(tail).toBe('rite-v10-old'.slice(-10))
    expect(head + tail).toBe('catalystlabs-blog-write-v10-old')
  })
})

describe('formatShortAge', () => {
  const now = Date.parse('2026-12-25T12:00:00Z')
  it.each([
    ['2026-12-25T11:59:30Z', 'now'],
    ['2026-12-25T11:48:00Z', '12m'],
    ['2026-12-25T07:00:00Z', '5h'],
    ['2026-12-22T12:00:00Z', '3d'],
    ['2026-12-10T12:00:00Z', 'Dec 10'],
    ['not a time', ''],
  ])('%s is %s', (time, expected) => {
    expect(formatShortAge(time, 'en-US', 'now', now)).toBe(expected)
  })
})
