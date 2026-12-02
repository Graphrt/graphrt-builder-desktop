import { callBackend, hasRealBackend } from './client'
import type { AppInfo } from './connectionTypes'
import { sampleAppInfoBackend } from './sampleBackend/appInfo'
import { getHost } from '@/host'

/** App version and data folder (Settings > Privacy and data, About). */

export async function getAppInfo(): Promise<AppInfo> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleAppInfoBackend.getAppInfo()
  const [version, dataFolderPath] = await Promise.all([getHost().app.version(), callBackend<string>('get_data_folder_path')])
  // The app has no update check yet, so it does not claim to be up to date.
  return { version, dataFolderPath, updateStatus: null }
}

/** Opens the data folder in Finder (Explorer / the file manager on other systems). */
export function revealDataFolder(): Promise<void> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleAppInfoBackend.revealDataFolder()
  return callBackend('reveal_data_folder')
}
