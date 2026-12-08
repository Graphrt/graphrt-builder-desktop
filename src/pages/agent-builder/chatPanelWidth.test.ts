import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import {
  chatPanelKeyBigStep,
  chatPanelKeyDelta,
  chatPanelKeyStep,
  chatPanelMaxWidth,
  chatPanelMinWidth,
  chatPanelWidthStorageKey,
  clampChatPanelWidth,
  readChatPanelWidth,
  writeChatPanelWidth,
} from './chatPanelWidth'
import { isChatToggleShortcut } from './useChatRailPreference'

describe('clampChatPanelWidth', () => {
  it('keeps a width inside 320px and 60% of the window', () => {
    expect(clampChatPanelWidth(450, 1440)).toBe(450)
    expect(clampChatPanelWidth(100, 1440)).toBe(320)
    expect(clampChatPanelWidth(5000, 1440)).toBe(864)
  })

  it('never drops the limit below the minimum on a tiny window', () => {
    expect(chatPanelMaxWidth(400)).toBe(chatPanelMinWidth)
    expect(clampChatPanelWidth(900, 400)).toBe(320)
  })

  it('rounds to whole pixels and treats a non-number as the minimum', () => {
    expect(clampChatPanelWidth(400.6, 1440)).toBe(401)
    expect(clampChatPanelWidth(Number.NaN, 1440)).toBe(320)
  })
})

describe('chatPanelKeyDelta', () => {
  it('moves the edge with the arrow keys, bigger with Shift', () => {
    expect(chatPanelKeyDelta('ArrowRight', false)).toBe(chatPanelKeyStep)
    expect(chatPanelKeyDelta('ArrowLeft', false)).toBe(-chatPanelKeyStep)
    expect(chatPanelKeyDelta('ArrowRight', true)).toBe(chatPanelKeyBigStep)
    expect(chatPanelKeyDelta('ArrowUp', false)).toBeNull()
  })
})

describe('chat width storage', () => {
  beforeEach(() => window.localStorage.clear())
  afterEach(() => vi.restoreAllMocks())

  it('reads back what was written and forgets on null', () => {
    expect(readChatPanelWidth()).toBeNull()
    writeChatPanelWidth(512.4)
    expect(window.localStorage.getItem(chatPanelWidthStorageKey)).toBe('512')
    expect(readChatPanelWidth()).toBe(512)
    writeChatPanelWidth(null)
    expect(readChatPanelWidth()).toBeNull()
  })

  it('ignores a stored value that is not a positive number', () => {
    for (const bad of ['abc', '0', '-20', '']) {
      window.localStorage.setItem(chatPanelWidthStorageKey, bad)
      expect(readChatPanelWidth()).toBeNull()
    }
  })

  it('works without storage (blocked site data)', () => {
    vi.spyOn(Storage.prototype, 'getItem').mockImplementation(() => {
      throw new Error('blocked')
    })
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
      throw new Error('blocked')
    })
    vi.spyOn(Storage.prototype, 'removeItem').mockImplementation(() => {
      throw new Error('blocked')
    })
    expect(readChatPanelWidth()).toBeNull()
    expect(() => writeChatPanelWidth(400)).not.toThrow()
    expect(() => writeChatPanelWidth(null)).not.toThrow()
  })
})

describe('isChatToggleShortcut', () => {
  const press = (init: Partial<Record<'key' | 'metaKey' | 'ctrlKey' | 'shiftKey' | 'altKey', boolean | string>>) => ({ key: '\\', metaKey: false, ctrlKey: false, shiftKey: false, altKey: false, ...init }) as Parameters<typeof isChatToggleShortcut>[0]

  it('is ⌘\\ on macOS and Ctrl+\\ elsewhere', () => {
    expect(isChatToggleShortcut(press({ metaKey: true }), true)).toBe(true)
    expect(isChatToggleShortcut(press({ ctrlKey: true }), true)).toBe(false)
    expect(isChatToggleShortcut(press({ ctrlKey: true }), false)).toBe(true)
    expect(isChatToggleShortcut(press({ metaKey: true }), false)).toBe(false)
  })

  it('ignores other keys and extra modifiers', () => {
    expect(isChatToggleShortcut(press({ ctrlKey: true, key: 'b' }), false)).toBe(false)
    expect(isChatToggleShortcut(press({ ctrlKey: true, shiftKey: true }), false)).toBe(false)
    expect(isChatToggleShortcut(press({ key: '\\' }), false)).toBe(false)
  })
})
