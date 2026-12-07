import { callBackend, hasRealBackend, listenToBackend } from './client'
import { sampleAppSettingsBackend } from './sampleBackend/appSettings'
import { getHost } from '@/host'
import type { AppSettings, DeletionSummary, ExportSummary } from './appSettingsTypes'
import { OPEN_NOTIFICATION_EVENT } from './notifications'
import type { NotificationTarget } from './notificationTypes'

/** Desktop preferences (Settings screen 22) and export and delete-all. */

export function getAppSettings(): Promise<AppSettings> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleAppSettingsBackend.getAppSettings()
  return callBackend('get_app_settings')
}

/** Stores every field and applies launch at login, the menu bar icon and keep awake. */
export function updateAppSettings(settings: AppSettings): Promise<AppSettings> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleAppSettingsBackend.updateAppSettings(settings)
  return callBackend('update_app_settings', { settings })
}

/**
 * Writes every agent (workflow, versions, schedules; never keys) as JSON to `path`,
 * an absolute path ending in `.json`.
 */
export function exportAgents(path: string): Promise<ExportSummary> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleAppSettingsBackend.exportAgents(path)
  return callBackend('export_agents', { path })
}

/** Deletes agents, runs, schedules and settings; optionally the saved keys too. */
export function deleteAllData(removeKeychainItems: boolean): Promise<DeletionSummary> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleAppSettingsBackend.deleteAllData(removeKeychainItems)
  return callBackend('delete_all_data', { removeKeychainItems })
}

/**
 * Where "Export all agents" writes: `~/Downloads/graphrt-agents-YYYY-MM-DD.json`.
 *
 * @param today - Date used in the file name (Date)
 * @returns Absolute path in the desktop app; a display path in the browser (Promise<string>)
 */
export async function defaultExportPath(today: Date = new Date()): Promise<string> {
  const fileName = `graphrt-agents-${today.toISOString().slice(0, 10)}.json`
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return `~/Downloads/${fileName}`
  return getHost().paths.inDownloads(fileName)
}

/** Calls `onOpen` with what a clicked system notification is about. Returns an unsubscribe function. */
export function subscribeToOpenNotificationRequests(onOpen: (target: NotificationTarget) => void): Promise<() => void> {
  return listenToBackend(OPEN_NOTIFICATION_EVENT, onOpen)
}
