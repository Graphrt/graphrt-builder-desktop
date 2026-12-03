import { auditActionGroups, emptyAuditFilterForm, isDateRangeBackwards, toAuditOutcome, toAuditQuery } from '../auditFilters'

describe('toAuditQuery', () => {
  it('leaves empty filters out', () => {
    expect(toAuditQuery(emptyAuditFilterForm)).toEqual({})
  })

  it('reads the days in this time zone and makes "until" the end of its day', () => {
    const query = toAuditQuery({ ...emptyAuditFilterForm, since: '2026-12-01', until: '2026-12-03' })
    expect(query.since).toEqual(new Date(2026, 11, 1))
    expect(query.until).toEqual(new Date(2026, 11, 4))
  })

  it('trims the actor and keeps action and outcome', () => {
    expect(toAuditQuery({ ...emptyAuditFilterForm, actor: '  ana@acme.test ', action: 'secret.', outcome: 'denied' })).toEqual({ actor: 'ana@acme.test', action: 'secret.', outcome: 'denied' })
  })

  it('ignores something that is not a day', () => {
    expect(toAuditQuery({ ...emptyAuditFilterForm, since: 'yesterday' })).toEqual({})
  })
})

describe('isDateRangeBackwards', () => {
  it('flags a start after the end, and only then', () => {
    expect(isDateRangeBackwards({ ...emptyAuditFilterForm, since: '2026-12-05', until: '2026-12-01' })).toBe(true)
    expect(isDateRangeBackwards({ ...emptyAuditFilterForm, since: '2026-12-01', until: '2026-12-01' })).toBe(false)
    expect(isDateRangeBackwards({ ...emptyAuditFilterForm, since: '2026-12-05' })).toBe(false)
  })
})

describe('toAuditOutcome', () => {
  it('knows the three outcomes and nothing else', () => {
    expect(toAuditOutcome('failed')).toBe('failed')
    expect(toAuditOutcome('whatever')).toBe('')
  })
})

describe('auditActionGroups', () => {
  it('offers every group the team server writes, the team itself first', () => {
    expect(auditActionGroups).toEqual(['workspace.', 'member.', 'invite.', 'secret.', 'project.', 'version.', 'registry.', 'service.', 'auth.'])
  })
})
