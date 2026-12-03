import { callBackend, hasRealBackend } from './client'
import type { AppInfo } from './connectionTypes'
import { sampleAppInfoBackend } from './sampleBackend/appInfo'
import { getHost, hostCan } from '@/host'

/** App version and data folder (Settings > Privacy and data, About). */

export async function getAppInfo(): Promise<AppInfo> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleAppInfoBackend.getAppInfo()
  // Studio's data lives on the team server: no folder of this computer to name.
  const dataFolderPath = hostCan('localDataFolder') ? callBackend<string>('get_data_folder_path') : Promise.resolve('')
  const [version, folder] = await Promise.all([getHost().app.version(), dataFolderPath])
  // The app has no update check yet, so it does not claim to be up to date.
  return { version, dataFolderPath: folder, updateStatus: null }
}

/** Opens the data folder in Finder (Explorer / the file manager on other systems). */
export function revealDataFolder(): Promise<void> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleAppInfoBackend.revealDataFolder()
  return callBackend('reveal_data_folder')
}
