import { callBackend, hasRealBackend, listenToBackend, toBackendError } from './client'
import { listRuns } from './runs'
import { sampleAppInfoBackend } from './sampleBackend/appInfo'
import { getHost, hostCan, type HostUpdate } from '@/host'
import { messages } from '@/i18n'

/**
 * Auto-update through the host's updater: in the desktop app `tauri-plugin-updater` (signed
 * bundles from the latest GitHub release, see `src-tauri/src/desktop/updater.rs`) and the
 * relaunch through the backend (`src/host/tauri.ts`, `src-tauri/src/desktop/relaunch.rs`). The update UI (`src/pages/updates`) talks only to this
 * module, so tests replace it with `vi.mock('@/api/updates')`.
 *
 * The browser preview and tests without a mock have no updater: {@link isUpdaterAvailable}
 * is false there and the other functions are never called.
 */

/** A newer version found by {@link checkForUpdate}. */
export interface AvailableUpdate {
  /** The new version, e.g. "0.2.0". */
  version: string
  /** The version running now. */
  currentVersion: string
  /** The release notes (the CHANGELOG section, Markdown), or null. */
  releaseNotes: string | null
  /** When the release was published (RFC 3339), or null. */
  publishedAt: string | null
}

/** Progress of {@link downloadUpdate}. */
export interface DownloadProgress {
  downloadedBytes: number
  /** Null when the server does not send the size. */
  totalBytes: number | null
}

/** Tauri event (no payload) the backend sends every few minutes so a check can run if due. */
export const UPDATE_CHECK_TICK_EVENT = 'app-update-check-tick'

/** Which moment of an update a system notification is about. */
export type UpdateNoticeStage = 'available' | 'ready'

/**
 * Why this copy of graphrt cannot replace itself (macOS): it was started from the mounted
 * disk image, or from a folder it cannot write to.
 */
export type UpdateInstallBlocker = 'runningFromDiskImage' | 'folderNotWritable'

/** The plugin's handle of the last update found; download and install act on it. */
let foundUpdate: HostUpdate | null = null

/** True in the desktop app; false in the browser preview and Studio, where nothing can be installed. */
export function isUpdaterAvailable(): boolean {
  return hostCan('updater')
}

/** The version running now (the sample version in the browser preview). */
export async function getCurrentVersion(): Promise<string> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return (await sampleAppInfoBackend.getAppInfo()).version
  return getHost().app.version()
}

/**
 * Asks the release endpoint whether a newer, signed version exists.
 *
 * @returns The update, or null when this version is the latest (Promise<AvailableUpdate | null>)
 * @throws Error - when the endpoint cannot be reached or its answer is invalid
 */
export async function checkForUpdate(): Promise<AvailableUpdate | null> {
  const update = await getHost().updater.check()
  if (!update) return null
  await foundUpdate?.close().catch(() => undefined)
  foundUpdate = update
  return {
    version: update.version,
    currentVersion: update.currentVersion,
    releaseNotes: update.body?.trim() || null,
    publishedAt: update.date ?? null,
  }
}

/**
 * Downloads the update found by the last {@link checkForUpdate} and verifies its
 * signature. Nothing is installed until {@link installUpdateAndRelaunch}.
 *
 * @param onProgress - Called as bytes arrive ((progress: DownloadProgress) => void)
 * @throws Error - when no update was found, the download fails or the signature is wrong
 */
export async function downloadUpdate(onProgress: (progress: DownloadProgress) => void): Promise<void> {
  const update = requireFoundUpdate()
  let downloadedBytes = 0
  let totalBytes: number | null = null
  await update.download((downloadEvent) => {
    if (downloadEvent.event === 'Started') totalBytes = downloadEvent.data.contentLength ?? null
    if (downloadEvent.event === 'Progress') downloadedBytes += downloadEvent.data.chunkLength
    onProgress({ downloadedBytes, totalBytes })
  })
}

/**
 * The update is installed, but the new version did not open (the backend saw it end right
 * after it started). This copy keeps running; the person opens graphrt again.
 */
export class UpdateInstalledNotReopenedError extends Error {
  constructor(readonly reason: string) {
    super(`The update is installed, but the new version did not open: ${reason}`)
    this.name = 'UpdateInstalledNotReopenedError'
  }
}

/**
 * Installs the downloaded update and starts the new version. On Windows the installer
 * closes graphrt and opens the new version itself.
 *
 * @throws Error - when nothing was downloaded or the install fails
 * @throws UpdateInstalledNotReopenedError - when the update is installed but the new version did not open
 */
export async function installUpdateAndRelaunch(): Promise<void> {
  const update = requireFoundUpdate()
  if (await getUpdateInstallBlocker()) throw new Error(messages().lib.moveToApplicationsBeforeUpdating)
  await update.install()
  try {
    await getHost().updater.relaunch()
  } catch (relaunchError) {
    throw new UpdateInstalledNotReopenedError(toBackendError(relaunchError).message)
  }
}

/**
 * Quits graphrt, as **Quit graphrt** in the tray menu does (for a desktop that shows no tray icon).
 *
 * @throws BackendError - when the backend cannot be reached
 */
export async function quitApp(): Promise<void> {
  await callBackend('quit_app')
}

/**
 * Why this copy of graphrt cannot install an update, or null when it can (always null
 * outside macOS and in the browser preview).
 *
 * @throws BackendError - when the backend cannot be reached
 */
export async function getUpdateInstallBlocker(): Promise<UpdateInstallBlocker | null> {
  if (!hostCan('updater')) return null
  return (await callBackend<UpdateInstallBlocker | null>('get_update_install_blocker')) ?? null
}

/**
 * Shows the system notification about a new version when "A new graphrt version" is on in
 * Settings > Notifications (the backend reads the setting).
 *
 * @returns Whether a notification was shown (Promise<boolean>)
 * @throws BackendError - when the notification cannot be shown
 */
export async function notifyAppUpdate(version: string, stage: UpdateNoticeStage): Promise<boolean> {
  if (!hostCan('updater')) return false
  return callBackend<boolean>('notify_app_update', { version, stage })
}

/**
 * Opens a link of the release notes in the browser. The backend accepts only http and https.
 *
 * @throws BackendError - `invalid_input` for any other link
 */
export async function openReleaseNotesLink(url: string): Promise<void> {
  if (!hostCan('updater')) {
    console.info(`Browser preview: would open ${url}`)
    return
  }
  await callBackend<void>('open_release_notes_link', { url })
}

/** Calls `onTick` each time the backend wakes the background check. Returns an unsubscribe function. */
export function subscribeToUpdateCheckTicks(onTick: () => void): Promise<() => void> {
  return listenToBackend<null>(UPDATE_CHECK_TICK_EVENT, () => onTick())
}

/** How many agent runs are in progress now (a restart would stop them). */
export async function countRunningRuns(): Promise<number> {
  return (await listRuns({ status: 'running' })).length
}

function requireFoundUpdate(): HostUpdate {
  if (!foundUpdate) throw new Error(messages().lib.noUpdateWasFoundYetCheck)
  return foundUpdate
}
