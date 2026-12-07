import type { Run } from '@/api/types'
import { buildWeekValue, defaultMinutesPerRun, formatSavedTime, minutesPerRunStorageKey, readMinutesPerRun, saveMinutesPerRun } from './weekValue'

const now = new Date('2026-12-07T12:00:00Z')

function makeRun(overrides: Partial<Run>): Run {
  return {
    id: 'run',
    agentId: 'agent',
    agentVersion: 1,
    trigger: 'manual',
    status: 'succeeded',
    startedAt: '2026-12-06T10:00:00Z',
    finishedAt: '2026-12-06T10:01:00Z',
    outputs: null,
    errorMessage: null,
    errorType: null,
    pauseReasons: null,
    ...overrides,
  }
}

describe('buildWeekValue', () => {
  it('counts only runs of the last 7 days and estimates the time saved from successful runs', () => {
    const runs = [
      makeRun({ id: 'a', outputs: { messages_sent: 20 } }),
      makeRun({ id: 'b', outputs: { messages_sent: 27 } }),
      makeRun({ id: 'c', status: 'failed' }),
      makeRun({ id: 'old', startedAt: '2026-11-20T10:00:00Z', outputs: { messages_sent: 999 } }),
      makeRun({ id: 'paused', status: 'paused' }),
    ]
    expect(buildWeekValue(runs, 15, now)).toEqual({
      succeededCount: 2,
      failedCount: 1,
      successPercent: 67,
      savedMinutes: 30,
      topResult: { value: '47', label: 'Messages sent' },
    })
  })

  it('has no success rate and no top result before any run finished', () => {
    const week = buildWeekValue([makeRun({ status: 'running' })], 10, now)
    expect(week).toMatchObject({ succeededCount: 0, failedCount: 0, successPercent: null, savedMinutes: 0, topResult: null })
  })
})

describe('formatSavedTime', () => {
  it('writes hours and minutes', () => {
    expect(formatSavedTime(45)).toBe('45 min')
    expect(formatSavedTime(120)).toBe('2 h')
    expect(formatSavedTime(150)).toBe('2 h 30 min')
  })
})

describe('minutes per run choice', () => {
  afterEach(() => window.localStorage.removeItem(minutesPerRunStorageKey))

  it('defaults, remembers a valid choice and ignores garbage', () => {
    expect(readMinutesPerRun()).toBe(defaultMinutesPerRun)
    saveMinutesPerRun(30)
    expect(readMinutesPerRun()).toBe(30)
    window.localStorage.setItem(minutesPerRunStorageKey, '7')
    expect(readMinutesPerRun()).toBe(defaultMinutesPerRun)
  })
})
