import { isDesktopApp } from './client'
import { getHost } from '@/host'
import type { WindowDragDropEvent } from '@/lib/fileDropRouter'

/**
 * Files dragged onto the desktop window and the generic file picker.
 *
 * In the desktop app the host reports drags for the whole webview with real filesystem paths
 * and positions in CSS pixels, so the drop zone router can hit-test elements (see
 * `src/host/tauri.ts`). The browser preview has no such events (zones use
 * HTML drag and drop there), so the subscription does nothing.
 */

/**
 * Listens to files dragged over and dropped on the app window (desktop only).
 *
 * @param onEvent - Called for enter, over, drop and leave
 * @returns An unsubscribe function
 */
export async function subscribeToWindowDragDrop(onEvent: (event: WindowDragDropEvent) => void): Promise<() => void> {
  if (!isDesktopApp()) return () => {}
  return getHost().onWindowDragDrop(onEvent)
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
