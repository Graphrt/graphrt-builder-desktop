import type { UsageSummary } from '@/api/usageSummaryTypes'
import type { RunRecord } from '@/pages/runs/runRecordTypes'
import { buildAdminOverview } from '../overviewNumbers'

const now = new Date(2026, 11, 3, 15, 0)

function record(id: string, status: RunRecord['status'], startedAt: Date): RunRecord {
  return { id, agentName: 'Agent', startedBy: 'You', when: '', result: '', status, timing: '', steps: [], output: '', rawLog: [], startedAt: startedAt.toISOString() }
}

const usage: UsageSummary = { from: '2026-12-01T00:00:00Z', runCount: 12, runsWithUsage: 9, usage: { promptTokens: 30_000, completionTokens: 18_000, totalTokens: 48_000 } }

describe('buildAdminOverview', () => {
  it('takes runs and tokens of the month from the usage summary', () => {
    const overview = buildAdminOverview(usage, [], now)
    expect(overview).toMatchObject({ runsThisMonth: 12, tokensThisMonth: 48_000, runsWithTokens: 9, failedToday: 0, latestFailed: [] })
  })

  it('counts only today\'s failures and lists the latest failed runs newest first', () => {
    const records = [
      record('old', 'failed', new Date(2026, 11, 1, 9, 0)),
      record('today-early', 'failed', new Date(2026, 11, 3, 8, 0)),
      record('today-late', 'failed', new Date(2026, 11, 3, 14, 0)),
      record('fine', 'done', new Date(2026, 11, 3, 10, 0)),
    ]
    const overview = buildAdminOverview(usage, records, now)
    expect(overview.failedToday).toBe(2)
    expect(overview.latestFailed.map((run) => run.id)).toEqual(['today-late', 'today-early', 'old'])
  })

  it('shows at most five failed runs', () => {
    const records = Array.from({ length: 8 }, (_, index) => record(`r${index}`, 'failed', new Date(2026, 11, 3, index, 0)))
    expect(buildAdminOverview(usage, records, now).latestFailed).toHaveLength(5)
  })

  it('has no month numbers while the usage is not read', () => {
    expect(buildAdminOverview(null, [], now)).toMatchObject({ runsThisMonth: null, tokensThisMonth: null })
  })
})
