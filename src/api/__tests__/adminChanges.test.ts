import { parseStudioChanges } from '../adminChanges'

describe('parseStudioChanges', () => {
  it('reads the fields the card shows', () => {
    const changes = parseStudioChanges({
      changes: [{ at_ms: 1_764_700_000_000, actor_id: 'a1', actor_name: 'Ayu', action: 'secret.set', target: 'CRM_TOKEN', outcome: 'ok' }],
    })
    expect(changes).toEqual([{ atMs: 1_764_700_000_000, actor: 'Ayu', action: 'secret.set', target: 'CRM_TOKEN', outcome: 'ok' }])
  })

  it('drops entries without an action or a time and reads an unknown outcome as done', () => {
    const changes = parseStudioChanges({ changes: [{ action: 'key.set' }, { at_ms: 1, action: '' }, 'text', { at_ms: 2, action: 'key.set', outcome: 'weird' }] })
    expect(changes).toHaveLength(1)
    expect(changes[0]).toMatchObject({ target: '', actor: '', outcome: 'ok' })
  })

  it('keeps denied and failed', () => {
    const changes = parseStudioChanges({ changes: [{ at_ms: 1, action: 'a', outcome: 'denied' }, { at_ms: 2, action: 'a', outcome: 'failed' }] })
    expect(changes.map((change) => change.outcome)).toEqual(['denied', 'failed'])
  })

  it('refuses an answer without a list', () => {
    expect(() => parseStudioChanges({})).toThrow()
  })
})
