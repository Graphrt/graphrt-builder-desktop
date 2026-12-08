import { useCallback, useState } from 'react'

/**
 * Whether the builder chat is folded into a thin rail while the Nodes view is open
 * (spec A gives the canvas the room). The choice is remembered per viewer in
 * localStorage; storage can be missing or blocked, so every access is guarded and the
 * page works without it.
 */

/** localStorage key of the folded / open choice ("1" folded, "0" open). */
export const chatRailStorageKey = 'graphrt.builder.nodesChatCollapsed'

/** Windows narrower than this start with the chat folded in the Nodes view when nothing was chosen yet. */
export const chatRailAutoCollapseWidth = 1320

/**
 * The stored choice, or null when there is none (or storage is unavailable).
 *
 * @returns True when folded, false when open, null when unknown (boolean | null)
 */
export function readChatRailPreference(): boolean | null {
  try {
    const storedValue = window.localStorage.getItem(chatRailStorageKey)
    if (storedValue === '1') return true
    if (storedValue === '0') return false
    return null
  } catch {
    return null
  }
}

/** Stores the choice; a blocked storage only means it is not remembered. */
export function writeChatRailPreference(isCollapsed: boolean): void {
  try {
    window.localStorage.setItem(chatRailStorageKey, isCollapsed ? '1' : '0')
  } catch {
    // Private windows and blocked site data: the choice lasts for this page only.
  }
}

/** True when the window starts narrower than {@link chatRailAutoCollapseWidth}. */
function startsOnNarrowWindow(): boolean {
  return typeof window !== 'undefined' && window.innerWidth < chatRailAutoCollapseWidth
}

export interface ChatRailPreference {
  isCollapsed: boolean
  setCollapsed: (isCollapsed: boolean) => void
  toggle: () => void
}

/**
 * The chat's fold state, remembered per viewer and shared by every tab. Until the viewer
 * chooses, the chat starts folded on a narrow window, but only where it asks for room
 * (the Nodes view): the other tabs keep it open.
 *
 * @param foldsOnNarrowWindow - True when the open tab gives the canvas the room (boolean)
 * @returns The state and setters (ChatRailPreference)
 */
export function useChatRailPreference(foldsOnNarrowWindow: boolean): ChatRailPreference {
  const [choice, setChoice] = useState<boolean | null>(readChatRailPreference)
  const [isNarrowAtStart] = useState(startsOnNarrowWindow)
  const isCollapsed = choice ?? (foldsOnNarrowWindow && isNarrowAtStart)
  const setCollapsed = useCallback((nextIsCollapsed: boolean) => {
    setChoice(nextIsCollapsed)
    writeChatRailPreference(nextIsCollapsed)
  }, [])
  const toggle = useCallback(() => setCollapsed(!isCollapsed), [setCollapsed, isCollapsed])
  return { isCollapsed, setCollapsed, toggle }
}

/** The parts of a keyboard event the fold shortcut reads. */
export interface ChatToggleKeyEvent {
  key: string
  metaKey: boolean
  ctrlKey: boolean
  shiftKey: boolean
  altKey: boolean
}

/**
 * True for the fold / open shortcut: ⌘\ on macOS, Ctrl+\ elsewhere. It works while typing
 * in the chat box too, since no text field uses it.
 */
export function isChatToggleShortcut(event: ChatToggleKeyEvent, isMac: boolean): boolean {
  const commandKey = isMac ? event.metaKey : event.ctrlKey
  return event.key === '\\' && commandKey && !event.shiftKey && !event.altKey
}
