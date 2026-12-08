import { useCallback, useEffect, useState } from 'react'
import { chatPanelMaxWidth, chatPanelMinWidth, clampChatPanelWidth, readChatPanelWidth, writeChatPanelWidth } from './chatPanelWidth'

export interface ChatPanelWidth {
  /** The chosen width kept inside the current window's limits, or null for the layout default. */
  width: number | null
  /** Moves the edge; `persist` false while a drag is going on, true for its last position. */
  setWidth: (width: number, persist: boolean) => void
  /** Back to the layout default (forgets the choice). */
  reset: () => void
  /** Current limits for the window, for the handle's accessible value. */
  limits: { min: number; max: number }
}

function currentWindowWidth(): number {
  return typeof window === 'undefined' ? 1440 : window.innerWidth
}

/**
 * The chat column's chosen width, remembered per viewer. The window can shrink after the
 * choice was made, so the width is clamped again on every window resize.
 *
 * @returns The width, its setters and limits (ChatPanelWidth)
 */
export function useChatPanelWidth(): ChatPanelWidth {
  const [storedWidth, setStoredWidth] = useState<number | null>(readChatPanelWidth)
  const [windowWidth, setWindowWidth] = useState(currentWindowWidth)
  useEffect(() => {
    const onResize = () => setWindowWidth(window.innerWidth)
    window.addEventListener('resize', onResize)
    return () => window.removeEventListener('resize', onResize)
  }, [])
  const setWidth = useCallback((nextWidth: number, persist: boolean) => {
    const clamped = clampChatPanelWidth(nextWidth, window.innerWidth)
    setStoredWidth(clamped)
    if (persist) writeChatPanelWidth(clamped)
  }, [])
  const reset = useCallback(() => {
    setStoredWidth(null)
    writeChatPanelWidth(null)
  }, [])
  const width = storedWidth === null ? null : clampChatPanelWidth(storedWidth, windowWidth)
  return { width, setWidth, reset, limits: { min: chatPanelMinWidth, max: chatPanelMaxWidth(windowWidth) } }
}
