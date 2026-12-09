import { useEffect, type ReactNode } from 'react'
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
  /** A drop anywhere on the page counts, not only over the area (see `useFileDropZone`); the overlay then covers the window. */
  coversWindow?: boolean
  /** Studio: dropped files go up in pieces that continue after a lost connection. */
  resumableUploads?: boolean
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
export function FileDropTarget({ accept, onDrop, acceptingText, refusingText, label, disabled = false, overlayAlign = 'center', coversWindow = false, resumableUploads = false, className, children }: FileDropTargetProps) {
  const { zoneRef, dragState, rejection, clearRejection, browserDropHandlers } = useFileDropZone({ accept, multiple: true, onDrop, disabled, coversWindow, resumable: resumableUploads })
  const t = useT().shell.fileDrop
  const isDragging = dragState !== 'idle'
  const statusText = rejection ?? (dragState === 'accepting' ? acceptingText : '')
  // What was refused (or failed to upload) in a drop stays visible after the drop, then goes by itself.
  const refusalAfterDrop = dragState === 'idle' ? rejection : null
  useEffect(() => {
    if (!refusalAfterDrop) return
    const timer = setTimeout(clearRejection, 9000)
    return () => clearTimeout(timer)
  }, [refusalAfterDrop, clearRejection])

  return (
    <div ref={zoneRef} role="group" aria-label={label} data-drag-state={dragState} {...(coversWindow ? {} : browserDropHandlers)} className={joinClassNames('relative', className)}>
      {children}
      {isDragging && (
        <div
          aria-hidden="true"
          className={joinClassNames(
            'pointer-events-none z-10 flex flex-col items-center gap-1.5 rounded-[18px] border-2 border-dashed text-center backdrop-blur-[1px]',
            coversWindow ? 'fixed inset-2' : 'absolute inset-0',
            overlayAlign === 'top' ? 'justify-start pt-40' : 'justify-center',
            dragState === 'refusing' ? 'border-danger-line bg-danger-tint/90 text-danger' : 'border-brand bg-brand-tint/90 text-brand',
          )}
        >
          <Icon name="upload" size={22} />
          <span className="text-[15px] font-semibold">{dragState === 'refusing' ? refusingText : acceptingText}</span>
          {rejection && <span className="px-4 text-[13px]">{rejection}</span>}
        </div>
      )}
      {refusalAfterDrop && (
        <p role="alert" className="fixed bottom-6 left-1/2 z-20 m-0 flex max-w-[min(520px,90vw)] -translate-x-1/2 items-start gap-3 rounded-[12px] border border-danger-line bg-danger-tint px-4 py-3 text-[13px] text-danger shadow-lg">
          <span className="min-w-0 flex-1">{refusalAfterDrop}</span>
          <button type="button" onClick={clearRejection} aria-label={t.dismiss} className="cursor-pointer border-0 bg-transparent p-0 font-semibold text-danger">
            ×
          </button>
        </p>
      )}
      <span role="status" aria-live="polite" className="sr-only">
        {refusalAfterDrop ? '' : statusText || (dragState === 'refusing' ? t.cannotBeAdded : '')}
      </span>
    </div>
  )
}
