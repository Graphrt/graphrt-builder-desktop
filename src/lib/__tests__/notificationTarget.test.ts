import { isNotificationTarget, pathForNotificationTarget } from '../notificationTarget'

describe('pathForNotificationTarget', () => {
  it('opens the run on its agent', () => {
    expect(pathForNotificationTarget({ kind: 'run', agentId: 'a 1', runId: 'r1' })).toBe('/agents/a%201/test?runId=r1')
  })

  it('opens the screens the other kinds are about', () => {
    expect(pathForNotificationTarget({ kind: 'inbox' })).toBe('/inbox')
    expect(pathForNotificationTarget({ kind: 'models' })).toBe('/connections/models')
    expect(pathForNotificationTarget({ kind: 'plugins' })).toBe('/plugins')
    expect(pathForNotificationTarget({ kind: 'deploy', agentId: 'a1' })).toBe('/agents/a1/online')
    expect(pathForNotificationTarget({ kind: 'agent', agentId: 'a1' })).toBe('/agents/a1/steps')
    expect(pathForNotificationTarget({ kind: 'knowledge', knowledgeBaseId: 'k1' })).toBe('/knowledge/k1')
  })

  it('opens a known Settings section, and Settings alone for an unknown one', () => {
    expect(pathForNotificationTarget({ kind: 'settings', section: 'updates' })).toBe('/settings?section=updates')
    expect(pathForNotificationTarget({ kind: 'settings', section: 'nonsense' })).toBe('/settings')
  })

  it('opens nothing for a notification that only informs', () => {
    expect(pathForNotificationTarget({ kind: 'none' })).toBeNull()
  })
})

describe('isNotificationTarget', () => {
  it('accepts the known kinds only', () => {
    expect(isNotificationTarget({ kind: 'inbox' })).toBe(true)
    expect(isNotificationTarget({ kind: 'other' })).toBe(false)
    expect(isNotificationTarget(null)).toBe(false)
    expect(isNotificationTarget('inbox')).toBe(false)
  })
})
