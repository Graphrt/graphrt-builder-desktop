/**
 * How wide the builder chat column is, when the viewer chose a width. Without a choice the
 * column keeps its layout default (shared in Steps, 360px in Nodes), so nothing here changes
 * the first run. The choice is remembered per viewer in localStorage; storage can be missing
 * or blocked, so every access is guarded and the page works without it.
 */

/** localStorage key of the chosen width in pixels. */
export const chatPanelWidthStorageKey = 'graphrt.builder.chatWidth'

/** The narrowest the chat column can be dragged to. */
export const chatPanelMinWidth = 320

/** The widest the chat column can be, as a share of the window width. */
export const chatPanelMaxWindowShare = 0.6

/** Pixels an arrow key moves the edge (Shift: the bigger step). */
export const chatPanelKeyStep = 16
export const chatPanelKeyBigStep = 64

/**
 * The widest allowed chat column for a window. A very small window still allows the minimum,
 * so the limit never drops below it.
 *
 * @param windowWidth - Inner width of the window in pixels (number)
 * @returns The maximum width in pixels (number)
 */
export function chatPanelMaxWidth(windowWidth: number): number {
  return Math.max(chatPanelMinWidth, Math.floor(windowWidth * chatPanelMaxWindowShare))
}

/**
 * Keeps a width between the minimum and the window's maximum. Not a finite number gives the minimum.
 *
 * @param width - Wanted width in pixels (number)
 * @param windowWidth - Inner width of the window in pixels (number)
 * @returns A whole number of pixels in range (number)
 *
 * @example
 * clampChatPanelWidth(900, 1440) // 864
 */
export function clampChatPanelWidth(width: number, windowWidth: number): number {
  if (!Number.isFinite(width)) return chatPanelMinWidth
  return Math.round(Math.min(Math.max(width, chatPanelMinWidth), chatPanelMaxWidth(windowWidth)))
}

/** The move a key press asks of the edge, in pixels (negative: narrower), or null for other keys. */
export function chatPanelKeyDelta(key: string, isShift: boolean): number | null {
  const step = isShift ? chatPanelKeyBigStep : chatPanelKeyStep
  if (key === 'ArrowLeft') return -step
  if (key === 'ArrowRight') return step
  return null
}

/**
 * The stored width, or null when there is none, it is not a number, or storage is unavailable.
 * The stored value is not clamped here: the window can differ from last time.
 */
export function readChatPanelWidth(): number | null {
  try {
    const storedValue = window.localStorage.getItem(chatPanelWidthStorageKey)
    if (storedValue === null) return null
    const width = Number(storedValue)
    return Number.isFinite(width) && width > 0 ? width : null
  } catch {
    return null
  }
}

/** Stores the width, or forgets it for null (the layout default); a blocked storage only means it is not remembered. */
export function writeChatPanelWidth(width: number | null): void {
  try {
    if (width === null) window.localStorage.removeItem(chatPanelWidthStorageKey)
    else window.localStorage.setItem(chatPanelWidthStorageKey, String(Math.round(width)))
  } catch {
    // Private windows and blocked site data: the choice lasts for this page only.
  }
}
