import { describe, expect, it } from 'vitest'
import { isTestRunRequested, testRunRequestState } from './testRunRequest'

describe('isTestRunRequested', () => {
  it('is true only for the state a new build opens the builder with', () => {
    expect(isTestRunRequested(testRunRequestState)).toBe(true)
    expect(isTestRunRequested(null)).toBe(false)
    expect(isTestRunRequested(undefined)).toBe(false)
    expect(isTestRunRequested({})).toBe(false)
    expect(isTestRunRequested({ testRun: 'yes' })).toBe(false)
    expect(isTestRunRequested('testRun')).toBe(false)
  })
})
