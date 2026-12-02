import { useCallback, useEffect, useRef, useState } from 'react'
import { getAppSettings } from '@/api/appSettings'
import {
  checkForUpdate,
  downloadUpdate,
  getUpdateInstallBlocker,
  isUpdaterAvailable,
  subscribeToUpdateCheckTicks,
  type AvailableUpdate,
  type UpdateInstallBlocker,
} from '@/api/updates'
import { describeError } from '@/lib/agentDisplay'
import { CHECK_WAKE_INTERVAL_MS, isCheckDue, type CheckWakeReason, type LastCheck } from './checkSchedule'
import { calculateDownloadPercent, type UpdateStatus } from './updateContext'

/** Reads "Automatically download updates"; on by default, also when settings cannot be read. */
async function readAutoDownloadSetting(): Promise<boolean> {
  try {
    return (await getAppSettings()).autoDownloadUpdates
  } catch (settingsError) {
    console.warn('Could not read the automatic download setting; downloading the update', settingsError)
    return true
  }
}

/** Why this copy cannot install updates; null when it can or when that cannot be told (the install checks again). */
async function readInstallBlocker(): Promise<UpdateInstallBlocker | null> {
  try {
    return await getUpdateInstallBlocker()
  } catch (blockerError) {
    console.warn('Could not tell whether this copy of graphrt can install updates', blockerError)
    return null
  }
}

function hasUpdate(status: UpdateStatus): boolean {
  return status.kind === 'available' || status.kind === 'downloading' || status.kind === 'ready'
}

export interface UpdateStatusControls {
  status: UpdateStatus
  /** Why updates cannot be installed here (macOS: started from the disk image); null when they can. */
  installBlocker: UpdateInstallBlocker | null
  /** Checks for a newer version; `isQuiet` keeps the current status on screen while checking. */
  runCheck: (isQuiet: boolean) => Promise<void>
  downloadNow: () => Promise<void>
}

export interface UpdateCheckTiming {
  /** Time between regular background checks (wall clock). */
  checkIntervalMs: number
  /** How often the window asks whether a check is due. */
  wakeIntervalMs?: number
  /** Wall clock; override for tests. */
  now?: () => number
}

/**
 * Finds and downloads new versions: checks on launch, then whenever a check is due (see
 * `checkSchedule.ts`): woken by a short timer, the backend's tick, the window coming back
 * and the network coming back. Downloads right away when automatic download is on and this
 * copy can install updates. One check or download runs at a time; nothing is checked once
 * an update is downloaded.
 *
 * @param timing - Check interval and overrides (UpdateCheckTiming)
 * @returns The status and the check / download actions (UpdateStatusControls)
 */
export function useUpdateStatus({ checkIntervalMs, wakeIntervalMs = CHECK_WAKE_INTERVAL_MS, now = Date.now }: UpdateCheckTiming): UpdateStatusControls {
  const [status, setStatus] = useState<UpdateStatus>(() => (isUpdaterAvailable() ? { kind: 'idle' } : { kind: 'unavailable' }))
  const [installBlocker, setInstallBlocker] = useState<UpdateInstallBlocker | null>(null)
  const statusRef = useRef(status)
  statusRef.current = status
  const isWorkingRef = useRef(false)
  const lastCheckRef = useRef<LastCheck>({ startedAt: null, failed: false })

  const download = useCallback(async (update: AvailableUpdate) => {
    setStatus({ kind: 'downloading', update, percent: null })
    try {
      await downloadUpdate((progress) =>
        setStatus({ kind: 'downloading', update, percent: calculateDownloadPercent(progress.downloadedBytes, progress.totalBytes) }),
      )
      setStatus({ kind: 'ready', update })
    } catch (downloadError) {
      setStatus({ kind: 'available', update, downloadError: describeError(downloadError) })
    }
  }, [])

  const runCheck = useCallback(
    async (isQuiet: boolean) => {
      if (!isUpdaterAvailable() || isWorkingRef.current || statusRef.current.kind === 'ready') return
      isWorkingRef.current = true
      lastCheckRef.current = { startedAt: now(), failed: false }
      if (!isQuiet) setStatus({ kind: 'checking' })
      try {
        const update = await checkForUpdate()
        if (!update) {
          setStatus({ kind: 'upToDate' })
          return
        }
        const blocker = await readInstallBlocker()
        setInstallBlocker(blocker)
        if (blocker === null && (await readAutoDownloadSetting())) await download(update)
        else setStatus({ kind: 'available', update, downloadError: null })
      } catch (checkError) {
        console.warn('Could not check for updates', checkError)
        lastCheckRef.current = { ...lastCheckRef.current, failed: true }
        // A background check that fails (offline for a moment) keeps an update already found on screen.
        if (!isQuiet || !hasUpdate(statusRef.current)) setStatus({ kind: 'checkFailed', message: describeError(checkError) })
      } finally {
        isWorkingRef.current = false
      }
    },
    [download, now],
  )

  const downloadNow = useCallback(async () => {
    const currentStatus = statusRef.current
    if (currentStatus.kind !== 'available' || isWorkingRef.current) return
    isWorkingRef.current = true
    try {
      await download(currentStatus.update)
    } finally {
      isWorkingRef.current = false
    }
  }, [download])

  const checkIfDue = useCallback(
    (reason: CheckWakeReason) => {
      if (isCheckDue(lastCheckRef.current, now(), reason, checkIntervalMs)) void runCheck(true)
    },
    [runCheck, now, checkIntervalMs],
  )

  useEffect(() => {
    if (!isUpdaterAvailable()) return
    void runCheck(true)
    const wakeTimer = window.setInterval(() => checkIfDue('tick'), wakeIntervalMs)
    const onReturn = () => {
      if (document.visibilityState === 'visible') checkIfDue('returned')
    }
    window.addEventListener('focus', onReturn)
    window.addEventListener('online', onReturn)
    document.addEventListener('visibilitychange', onReturn)
    let isActive = true
    let unsubscribeFromTicks: (() => void) | null = null
    subscribeToUpdateCheckTicks(() => checkIfDue('tick'))
      .then((unsubscribe) => {
        if (isActive) unsubscribeFromTicks = unsubscribe
        else unsubscribe()
      })
      .catch((subscribeError: unknown) => console.warn('Could not listen for update check ticks; checking on a timer only', subscribeError))
    return () => {
      isActive = false
      window.clearInterval(wakeTimer)
      window.removeEventListener('focus', onReturn)
      window.removeEventListener('online', onReturn)
      document.removeEventListener('visibilitychange', onReturn)
      unsubscribeFromTicks?.()
    }
  }, [runCheck, checkIfDue, wakeIntervalMs])

  return { status, installBlocker, runCheck, downloadNow }
}
