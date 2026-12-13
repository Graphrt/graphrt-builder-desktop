import { hostCan } from '@/host'
import { callBackend, hasRealBackend } from './client'
import type { BeginRecordingRequest, Draft, LoginCheck, RecorderView, SaveRecordingRequest, WatchSupport } from './browserRecorderTypes'
import { listInstalledPlugins } from './plugins'
import type { InstalledPlugin } from './pluginTypes'
import type { Agent } from './types'

/** The plugin that records. */
export const browserAutomationPlugin = 'browser-automation'

/**
 * Whether this app can record a browser task: the desktop app only, because the window opens on
 * this computer's screen. (Graphrt Studio's server has no screen of the person.)
 */
export function canRecordBrowser(): boolean {
  return hasRealBackend() && hostCan('nativeFileDialogs')
}

/**
 * The recording plugin as installed, or `null` when it is not installed (or this app cannot record).
 * The New agent screen offers recording only when it is there.
 */
export async function findBrowserRecorderPlugin(): Promise<InstalledPlugin | null> {
  if (!canRecordBrowser()) return null
  const plugins = await listInstalledPlugins()
  return plugins.find((plugin) => plugin.name === browserAutomationPlugin) ?? null
}

/**
 * Whether a test run of an agent that opens a browser page can be watched: on this computer's screen, with
 * the plugin new enough. Anything else (including the web app) is `unavailable`.
 */
export async function getBrowserWatchSupport(): Promise<WatchSupport> {
  if (!canRecordBrowser()) return 'unavailable'
  return callBackend('browser_watch_support')
}

/**
 * Opens the browser window: the login page when `logInFirst`, else the page to record on.
 * @throws BackendError - a bad name, address or site list (`invalid_input`), or the plugin's own refusal
 */
export function beginBrowserRecording(request: BeginRecordingRequest): Promise<RecorderView> {
  return callBackend('begin_browser_recording', { request })
}

/** "I'm logged in": checks the saved login and starts recording. */
export function finishBrowserLogin(): Promise<LoginCheck> {
  return callBackend('finish_browser_login')
}

/** The recording so far; poll about once a second. */
export function getBrowserRecording(): Promise<RecorderView> {
  return callBackend('get_browser_recording')
}

export function pauseBrowserRecording(): Promise<RecorderView> {
  return callBackend('pause_browser_recording')
}

export function resumeBrowserRecording(): Promise<RecorderView> {
  return callBackend('resume_browser_recording')
}

/** Marks a typing step as sensitive (or clears the mark): its value is dropped when recording stops. */
export function markBrowserStepSensitive(n: number, sensitive: boolean): Promise<RecorderView> {
  return callBackend('mark_browser_step_sensitive', { n, sensitive })
}

/** Stops recording, closes the window and returns the workflow to review. */
export function stopBrowserRecording(): Promise<Draft> {
  return callBackend('stop_browser_recording')
}

/** Throws the recording away and closes the window. */
export function cancelBrowserRecording(): Promise<void> {
  return callBackend('cancel_browser_recording')
}

/** Saves the reviewed workflow as an agent. */
export function saveBrowserRecording(request: SaveRecordingRequest): Promise<Agent> {
  return callBackend('save_browser_recording', { request })
}
