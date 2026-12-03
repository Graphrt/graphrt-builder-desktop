import { auditExportUrl, auditQueryString, parseAuditPage } from '../adminAudit'

describe('auditQueryString', () => {
  it('sends only what is set, dates as RFC 3339', () => {
    const query = auditQueryString({ since: new Date('2026-12-01T00:00:00Z'), actor: 'ana@acme.test', outcome: 'failed', limit: 25, cursor: '40' })
    expect(new URLSearchParams(query).get('since')).toBe('2026-12-01T00:00:00.000Z')
    expect(new URLSearchParams(query).get('actor')).toBe('ana@acme.test')
    expect(new URLSearchParams(query).get('outcome')).toBe('failed')
    expect(new URLSearchParams(query).get('limit')).toBe('25')
    expect(new URLSearchParams(query).get('cursor')).toBe('40')
    expect(new URLSearchParams(query).has('until')).toBe(false)
  })
})

describe('auditExportUrl', () => {
  it('exports every page of the same filters: no cursor, no limit', () => {
    const url = auditExportUrl({ action: 'secret.', cursor: '40', limit: 25 })
    expect(url).toBe('/api/admin/audit/export?action=secret.')
  })

  it('has no query string without filters', () => {
    expect(auditExportUrl({})).toBe('/api/admin/audit/export')
  })
})

describe('parseAuditPage', () => {
  const entry = { seq: 7, at_ms: 1_764_700_000_000, event: { actor: { kind: 'user', id: 'acct_1', email: 'ana@acme.test', role: 'owner' }, action: 'member.role', target: 'acct_2', outcome: 'ok' } }

  it('reads the entries of the team server and the next cursor', () => {
    const page = parseAuditPage({ entries: [entry], next_cursor: 'c2' })
    expect(page.nextCursor).toBe('c2')
    expect(page.entries).toEqual([{ seq: 7, atMs: 1_764_700_000_000, actor: 'ana@acme.test', actorRole: 'owner', action: 'member.role', target: 'acct_2', outcome: 'ok' }])
  })

  it('reads a flat entry and the team server cursor name', () => {
    const page = parseAuditPage({ entries: [{ seq: 3, atMs: 5, actor: 'Budi', action: 'secret.set', outcome: 'denied' }], next_before_seq: 3 })
    expect(page.entries[0]).toMatchObject({ actor: 'Budi', action: 'secret.set', outcome: 'denied', target: null })
    expect(page.nextCursor).toBe('3')
  })

  it('has no cursor on the last page and drops entries it cannot read', () => {
    const page = parseAuditPage({ entries: [entry, { seq: 1 }, 'nope'] })
    expect(page.nextCursor).toBeNull()
    expect(page.entries).toHaveLength(1)
  })

  it('refuses an answer that is not a page', () => {
    expect(() => parseAuditPage({ error: 'x' })).toThrow('something unexpected')
  })
})
