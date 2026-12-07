import type { ReactNode } from 'react'
import { joinClassNames } from '@/components/ui'
import { Icon } from '@/components/ui'
import type { DroppedItem, FileDropAccept } from '@/lib/fileDrop'
import { useT } from '@/i18n'
import { useFileDropZone } from './useFileDropZone'

export interface FileDropTargetProps {
  /** What the area takes; anything else is refused with a message. */
  accept: FileDropAccept
  /** Called with the accepted dropped items (absolute paths in the desktop app, names in the preview). */
  onDrop: (items: DroppedItem[]) => void
  /** What the overlay says while an accepted drag is over the area ("Drop to attach"). */
  acceptingText: string
  /** What the overlay says while a refused drag is over the area. */
  refusingText: string
  /** The drop label read by assistive technology, e.g. "Drop files (Excel, CSV, PDF)". */
  label: string
  disabled?: boolean
  /** Where the overlay's message sits: the middle (default), or near the top for an area taller than the window. */
  overlayAlign?: 'center' | 'top'
  className?: string
  children: ReactNode
}

/**
 * A whole area (a prompt box, a page's form) that takes dragged files without any button: while
 * a drag is over it an overlay says "Drop to attach" or why the files are refused, and nothing
 * about its content moves. It has no Choose button of its own; the content brings one so the
 * keyboard can do the same. Desktop drops arrive with real paths through the window router,
 * browser and Studio drops through HTML drag and drop (see `useFileDropZone`).
 */
export function FileDropTarget({ accept, onDrop, acceptingText, refusingText, label, disabled = false, overlayAlign = 'center', className, children }: FileDropTargetProps) {
  const { zoneRef, dragState, rejection, browserDropHandlers } = useFileDropZone({ accept, multiple: true, onDrop, disabled })
  const t = useT().shell.fileDrop
  const isDragging = dragState !== 'idle'
  const statusText = rejection ?? (dragState === 'accepting' ? acceptingText : '')

  return (
    <div ref={zoneRef} role="group" aria-label={label} data-drag-state={dragState} {...browserDropHandlers} className={joinClassNames('relative', className)}>
      {children}
      {isDragging && (
        <div
          aria-hidden="true"
          className={joinClassNames(
            'pointer-events-none absolute inset-0 z-10 flex flex-col items-center gap-1.5 rounded-[18px] border-2 border-dashed text-center backdrop-blur-[1px]',
            overlayAlign === 'top' ? 'justify-start pt-40' : 'justify-center',
            dragState === 'refusing' ? 'border-danger-line bg-danger-tint/90 text-danger' : 'border-brand bg-brand-tint/90 text-brand',
          )}
        >
          <Icon name="upload" size={22} />
          <span className="text-[15px] font-semibold">{dragState === 'refusing' ? refusingText : acceptingText}</span>
          {rejection && <span className="px-4 text-[13px]">{rejection}</span>}
        </div>
      )}
      <span role="status" aria-live="polite" className="sr-only">
        {statusText || (dragState === 'refusing' ? t.cannotBeAdded : '')}
      </span>
    </div>
  )
}
