/**
 * Router state a freshly built agent opens the builder with, so the builder runs its "Test run"
 * once. It is router state, not a search parameter, so it is gone when the person comes back
 * to the agent later and the screen is not changed.
 */
export const testRunRequestState = { testRun: true } as const

/** Whether the builder was opened right after a build, to run the test. */
export function isTestRunRequested(state: unknown): boolean {
  return typeof state === 'object' && state !== null && 'testRun' in state && state.testRun === true
}
