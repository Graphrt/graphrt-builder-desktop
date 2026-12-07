import type { DesktopPlatform } from '@/lib/platform'

/**
 * Where a file drag is, in CSS pixels, from the position Tauri reports.
 *
 * Tauri types the position as physical pixels, and macOS and Windows give them. The Linux webview
 * (WebKitGTK) reports GTK's widget coordinates as they are, and GTK counts in logical pixels
 * already (wry's `drag_motion` handler passes them through unscaled), so dividing by the
 * display's scale would move the pointer up and left on a HiDPI screen and the drop would land on
 * the wrong area or none.
 *
 * @param position - The position of the drag event (`{ x, y }`)
 * @param scale - `window.devicePixelRatio`
 * @param platform - The desktop system the app runs on
 */
export function dragPositionInCssPixels(position: { x: number; y: number }, scale: number, platform: DesktopPlatform): { x: number; y: number } {
  if (platform === 'linux') return { x: position.x, y: position.y }
  return { x: position.x / scale, y: position.y / scale }
}
