import { useEffect, useMemo, useState, type ReactNode } from 'react'
import { useLocation } from 'react-router-dom'
import { getCurrentVersion } from '@/api/updates'
import { routePaths } from '@/routes'
import { AppUpdateContext, type AppUpdateControls } from './updateContext'
import { UpdateReadyBanner } from './UpdateReadyBanner'
import { useRestartFlow } from './useRestartFlow'
import { UPDATE_CHECK_INTERVAL_MS } from './checkSchedule'
import { useUpdateNotices } from './useUpdateNotices'
import { useUpdateStatus } from './useUpdateStatus'

/** While "Restart when idle" waits, running runs are re-counted this often (and on every status change). */
export const IDLE_POLL_INTERVAL_MS = 15 * 1000

interface AppUpdateProviderProps {
  children: ReactNode
  /** Override for tests. */
  checkIntervalMs?: number
  /** Override for tests: how often the window asks whether a check is due. */
  wakeIntervalMs?: number
  /** Override for tests: the wall clock (a stable function). */
  now?: () => number
  /** Override for tests. */
  idlePollIntervalMs?: number
}

function useCurrentVersion(): string | null {
  const [currentVersion, setCurrentVersion] = useState<string | null>(null)
  useEffect(() => {
    let isMounted = true
    getCurrentVersion()
      .then((version) => {
        if (isMounted) setCurrentVersion(version)
      })
      .catch((versionError: unknown) => console.warn('Could not read the app version', versionError))
    return () => {
      isMounted = false
    }
  }, [])
  return currentVersion
}

/**
 * Keeps graphrt up to date for the whole app: checks quietly on launch and then every few
 * hours by the wall clock, also while the window is hidden and right after it comes back
 * (`checkSchedule.ts`); downloads in the background when "Automatically download updates"
 * is on; shows a small toast (not on Settings, which has its own Updates section) and a
 * system notification when a version is found or ready. Nothing restarts without the user,
 * and a restart never cuts running agents short without asking. Screens read the state
 * with `useAppUpdates`. Render inside the router.
 */
export function AppUpdateProvider({
  children,
  checkIntervalMs = UPDATE_CHECK_INTERVAL_MS,
  wakeIntervalMs,
  now,
  idlePollIntervalMs = IDLE_POLL_INTERVAL_MS,
}: AppUpdateProviderProps) {
  const { status, installBlocker, runCheck, downloadNow } = useUpdateStatus({ checkIntervalMs, wakeIntervalMs, now })
  useUpdateNotices(status)
  const { restartState, requestRestart, restartNow, restartWhenIdle, cancelRestart } = useRestartFlow(idlePollIntervalMs)
  const currentVersion = useCurrentVersion()
  const { pathname } = useLocation()

  const updateControls = useMemo<AppUpdateControls>(
    () => ({ status, installBlocker, currentVersion, checkNow: () => runCheck(false), downloadNow, restartState, requestRestart, restartNow, restartWhenIdle, cancelRestart }),
    [status, installBlocker, currentVersion, runCheck, downloadNow, restartState, requestRestart, restartNow, restartWhenIdle, cancelRestart],
  )
  return (
    <AppUpdateContext.Provider value={updateControls}>
      {children}
      {pathname !== routePaths.settings && <UpdateReadyBanner updateControls={updateControls} />}
    </AppUpdateContext.Provider>
  )
}
