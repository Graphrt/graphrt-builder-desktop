import { isCheckDue, RECHECK_ON_RETURN_MS, RETRY_AFTER_FAILURE_MS, UPDATE_CHECK_INTERVAL_MS } from './checkSchedule'

const start = Date.UTC(2026, 11, 2, 9, 0, 0)
const minute = 60 * 1000

describe('isCheckDue', () => {
  it('is due before the first check', () => {
    expect(isCheckDue({ startedAt: null, failed: false }, start, 'tick')).toBe(true)
  })

  it('waits the full interval on timer ticks, measured with the wall clock', () => {
    const lastCheck = { startedAt: start, failed: false }
    expect(isCheckDue(lastCheck, start + 10 * minute, 'tick')).toBe(false)
    expect(isCheckDue(lastCheck, start + UPDATE_CHECK_INTERVAL_MS - 1, 'tick')).toBe(false)
    expect(isCheckDue(lastCheck, start + UPDATE_CHECK_INTERVAL_MS, 'tick')).toBe(true)
  })

  it('counts the time the computer slept: the first tick after a night checks', () => {
    expect(isCheckDue({ startedAt: start, failed: false }, start + 14 * 60 * minute, 'tick')).toBe(true)
  })

  it('checks sooner when the window comes back', () => {
    const lastCheck = { startedAt: start, failed: false }
    expect(isCheckDue(lastCheck, start + RECHECK_ON_RETURN_MS - 1, 'returned')).toBe(false)
    expect(isCheckDue(lastCheck, start + RECHECK_ON_RETURN_MS, 'returned')).toBe(true)
  })

  it('retries sooner after a failed check', () => {
    const failed = { startedAt: start, failed: true }
    expect(isCheckDue(failed, start + RETRY_AFTER_FAILURE_MS - 1, 'tick')).toBe(false)
    expect(isCheckDue(failed, start + RETRY_AFTER_FAILURE_MS, 'tick')).toBe(true)
  })

  it('never waits longer than a shorter interval', () => {
    expect(isCheckDue({ startedAt: start, failed: false }, start + 1000, 'returned', 500)).toBe(true)
  })

  it('checks when the clock was set back', () => {
    expect(isCheckDue({ startedAt: start, failed: false }, start - minute, 'tick')).toBe(true)
  })
})
