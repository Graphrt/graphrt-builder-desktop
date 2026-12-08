import { useRef, type KeyboardEvent, type PointerEvent } from 'react'
import { joinClassNames } from '@/components/ui'
import { messages } from '@/i18n'
import { chatPanelKeyDelta } from './chatPanelWidth'

interface ChatResizeHandleProps {
  /** The chat column's width right now (measured), the starting point of a drag or key press. */
  getPanelWidth: () => number
  /** The width chosen so far, for assistive technology; null while the layout default is used. */
  currentWidth: number | null
  limits: { min: number; max: number }
  onResize: (width: number, persist: boolean) => void
  onReset: () => void
}

/**
 * The thin edge between the chat and the canvas. Drag it (pointer capture, so it keeps
 * following outside the strip), use the left and right arrow keys, or double-click to go back
 * to the default width. It is a plain pointer drag, never an HTML drag: a file dragged into
 * the chat is a separate gesture and cannot start from here.
 */
export function ChatResizeHandle({ getPanelWidth, currentWidth, limits, onResize, onReset }: ChatResizeHandleProps) {
  const dragRef = useRef<{ startX: number; startWidth: number; lastWidth: number } | null>(null)
  const t = messages().builder

  function onPointerDown(event: PointerEvent<HTMLDivElement>) {
    if (event.button !== 0) return
    event.preventDefault()
    event.currentTarget.setPointerCapture(event.pointerId)
    const startWidth = getPanelWidth()
    dragRef.current = { startX: event.clientX, startWidth, lastWidth: startWidth }
    document.body.style.cursor = 'col-resize'
    document.body.style.userSelect = 'none'
  }
  function onPointerMove(event: PointerEvent<HTMLDivElement>) {
    const drag = dragRef.current
    if (!drag) return
    drag.lastWidth = drag.startWidth + (event.clientX - drag.startX)
    onResize(drag.lastWidth, false)
  }
  function endDrag(event: PointerEvent<HTMLDivElement>) {
    const drag = dragRef.current
    if (!drag) return
    dragRef.current = null
    document.body.style.cursor = ''
    document.body.style.userSelect = ''
    if (event.currentTarget.hasPointerCapture(event.pointerId)) event.currentTarget.releasePointerCapture(event.pointerId)
    if (drag.lastWidth !== drag.startWidth) onResize(drag.lastWidth, true)
  }
  function onKeyDown(event: KeyboardEvent<HTMLDivElement>) {
    if (event.key === 'Home') {
      event.preventDefault()
      onResize(limits.min, true)
      return
    }
    if (event.key === 'End') {
      event.preventDefault()
      onResize(limits.max, true)
      return
    }
    if (event.key === 'Enter') {
      event.preventDefault()
      onReset()
      return
    }
    const delta = chatPanelKeyDelta(event.key, event.shiftKey)
    if (delta === null) return
    event.preventDefault()
    onResize(getPanelWidth() + delta, true)
  }

  return (
    <div
      role="separator"
      aria-orientation="vertical"
      aria-label={t.resizeTheChat}
      aria-valuemin={limits.min}
      aria-valuemax={limits.max}
      aria-valuenow={currentWidth ?? undefined}
      title={t.resizeTheChatHint}
      tabIndex={0}
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={endDrag}
      onPointerCancel={endDrag}
      onDoubleClick={onReset}
      onKeyDown={onKeyDown}
      draggable={false}
      className={joinClassNames(
        'group absolute inset-y-0 -right-1 z-20 hidden w-2 cursor-col-resize touch-none select-none outline-none lg:block',
        'focus-visible:bg-brand-tint',
      )}
    >
      <span aria-hidden="true" className="absolute inset-y-0 left-[3px] w-0.5 bg-transparent transition-colors group-hover:bg-brand group-focus-visible:bg-brand group-active:bg-brand" />
    </div>
  )
}
