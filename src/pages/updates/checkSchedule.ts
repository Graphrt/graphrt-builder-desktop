/**
 * When the background update check runs. Timers alone are not enough: the window is usually
 * hidden (closing it only hides it), a hidden webview's timers are throttled, and a timer's
 * clock stands still while the computer sleeps, so a plain six-hour `setInterval` could go
 * days without a check. Instead several wake-ups (a short timer, a tick from the backend,
 * the window coming back, the network coming back) ask {@link isCheckDue}, which measures
 * with the wall clock since the last check.
 */

/** A regular check is due this long after the last one. */
export const UPDATE_CHECK_INTERVAL_MS = 4 * 60 * 60 * 1000
/** When the window comes back (or the network does), a check is due this long after the last one. */
export const RECHECK_ON_RETURN_MS = 30 * 60 * 1000
/** After a failed check (offline, the release server busy), the next one is due this soon. */
export const RETRY_AFTER_FAILURE_MS = 30 * 60 * 1000
/** How often the window asks {@link isCheckDue} by itself; most asks cost nothing. */
export const CHECK_WAKE_INTERVAL_MS = 5 * 60 * 1000

/** What woke the check: a timer tick, or the user (window shown / focused, network back). */
export type CheckWakeReason = 'tick' | 'returned'

export interface LastCheck {
  /** Wall-clock time (ms since the epoch) the last check started; null before the first. */
  startedAt: number | null
  /** Whether that check failed. */
  failed: boolean
}

/**
 * Whether a background check should run now.
 *
 * @param lastCheck - The last check (LastCheck)
 * @param now - Wall-clock time in ms since the epoch (number)
 * @param reason - What woke the check (CheckWakeReason)
 * @param intervalMs - Time between regular checks (number)
 * @returns True when a check is due (boolean)
 *
 * @example
 * isCheckDue({ startedAt: null, failed: false }, Date.now(), 'tick', UPDATE_CHECK_INTERVAL_MS) // true
 */
export function isCheckDue(lastCheck: LastCheck, now: number, reason: CheckWakeReason, intervalMs: number = UPDATE_CHECK_INTERVAL_MS): boolean {
  if (lastCheck.startedAt === null) return true
  const elapsedMs = now - lastCheck.startedAt
  // The clock was set back: the last check's time means nothing now.
  if (elapsedMs < 0) return true
  const waitMs = lastCheck.failed ? Math.min(intervalMs, RETRY_AFTER_FAILURE_MS) : reason === 'returned' ? Math.min(intervalMs, RECHECK_ON_RETURN_MS) : intervalMs
  return elapsedMs >= waitMs
}
