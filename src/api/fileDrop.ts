import { toBackendError } from './client'
import { getHost, hostCan } from '@/host'
import type { WindowDragDropEvent } from '@/lib/fileDropRouter'
import type { FolderFile } from '@/host/types'
import { reportUploadProgress } from './uploadProgress'

/**
 * Files dragged onto the desktop window and the generic file picker.
 *
 * In the desktop app the host reports drags for the whole webview with real filesystem paths
 * and positions in CSS pixels, so the drop zone router can hit-test elements (see
 * `src/host/tauri.ts`). The browser preview and Studio have no such events (zones use
 * HTML drag and drop there), so the subscription does nothing. In Studio, files picked or
 * dropped in the page are uploaded to the server first ({@link pathsOfPageFiles}).
 */

/**
 * Listens to files dragged over and dropped on the app window (desktop only).
 *
 * @param onEvent - Called for enter, over, drop and leave
 * @returns An unsubscribe function
 */
export async function subscribeToWindowDragDrop(onEvent: (event: WindowDragDropEvent) => void): Promise<() => void> {
  if (!hostCan('windowFileDrop')) return () => {}
  return getHost().onWindowDragDrop(onEvent)
}

/**
 * The paths that stand for files picked with a file input or dropped in the page: the paths
 * the Studio server saved the uploads at, or the plain names in the browser preview.
 *
 * @param files - Files from an `<input type="file">` or a drop (File[])
 * @param options - `resumable`: send in pieces that continue after a lost connection, with a progress notice (large files)
 * @returns One path per file, in the same order (string[])
 * @throws BackendError - when the upload fails
 */
export async function pathsOfPageFiles(files: readonly File[], options?: { resumable?: boolean }): Promise<string[]> {
  if (!hostCan('fileUploads')) return files.map((file) => file.name)
  try {
    if (options?.resumable) return await getHost().files.upload(files, { resumable: true, onProgress: reportUploadProgress })
    return await getHost().files.upload(files)
  } catch (rawError) {
    throw toBackendError(rawError)
  } finally {
    if (options?.resumable) reportUploadProgress(null)
  }
}

/**
 * Sends the files of a folder (or several files picked together) into one folder on the server, in
 * pieces that continue after a lost connection, and resolves to that folder's path.
 *
 * @param files - Each file with its path inside the folder, starting with the folder's name
 * @throws BackendError - when the upload fails
 */
export async function pathOfUploadedFolder(files: readonly FolderFile[]): Promise<string> {
  try {
    return await getHost().files.uploadFolder(files, { resumable: true, onProgress: reportUploadProgress })
  } catch (rawError) {
    throw toBackendError(rawError)
  } finally {
    reportUploadProgress(null)
  }
}

/** True when picked files come from a file input in the page rather than the system picker. */
export function picksFilesInPage(): boolean {
  return !hostCan('nativeFileDialogs')
}

/**
 * Opens the system picker for one or several files of any type (desktop only).
 *
 * @param title - Dialog title (string)
 * @param multiple - Allow several files (boolean)
 * @returns Absolute paths, empty when the picker was closed (string[])
 */
export async function pickFilePaths(title: string, multiple: boolean): Promise<string[]> {
  return getHost().dialogs.open({ title, multiple, directory: false })
}

/**
 * Opens the browser's file picker from code (Studio, where the backend has no system dialog)
 * and resolves to the chosen files, or none when the person closes it. Call it straight from
 * the click handler: browsers only open the picker during a click.
 *
 * @param multiple - Allow several files (boolean)
 * @returns The chosen files, empty when the picker was closed (File[])
 */
export function choosePageFiles(multiple: boolean): Promise<File[]> {
  return new Promise((resolve) => {
    const input = document.createElement('input')
    input.type = 'file'
    input.multiple = multiple
    input.hidden = true
    const finish = (files: File[]) => {
      input.remove()
      resolve(files)
    }
    input.addEventListener('change', () => finish(Array.from(input.files ?? [])), { once: true })
    input.addEventListener('cancel', () => finish([]), { once: true })
    document.body.append(input)
    input.click()
  })
}
