import { useEffect, useId, useRef, type ReactNode } from 'react'
import { Icon, joinClassNames, popupBorderClassNames } from '@/components/ui'
import { keepTabFocusInside, useFocusOnOpenAndRestore } from '@/pages/onboarding/useDialogFocusTrap'
import { messages } from '@/i18n'

interface DeployDialogProps {
  title: string
  /** Shown left of the title, e.g. a provider logo. */
  leading?: ReactNode
  onClose: () => void
  children: ReactNode
  /** Buttons at the bottom right, kept in view while the content scrolls. */
  footer?: ReactNode
  /** Where focus goes on open: the close button (default) or the first text field, for forms. */
  initialFocus?: 'close' | 'firstField'
  /** True to close on a click on the dimmed backdrop (a click that also started there). */
  closeOnOverlayClick?: boolean
}

const firstFieldSelector = 'input:not([type="hidden"]):not([disabled]), textarea:not([disabled]), select:not([disabled])'

/**
 * A modal popup for the Connect flows (Put it online, and the AI model keys on Connections):
 * focus moves in on open and back on close, Tab stays inside, Escape and the close button call
 * `onClose`. A tall content scrolls inside the popup while the title and the footer stay put.
 */
export function DeployDialog({ title, leading, onClose, children, footer, initialFocus = 'close', closeOnOverlayClick = false }: DeployDialogProps) {
  const titleId = useId()
  const dialogRef = useRef<HTMLDivElement>(null)
  const closeButtonRef = useRef<HTMLButtonElement>(null)
  const pressStartedOnOverlay = useRef(false)
  useFocusOnOpenAndRestore(closeButtonRef)

  useEffect(() => {
    if (initialFocus !== 'firstField') return
    dialogRef.current?.querySelector<HTMLElement>(firstFieldSelector)?.focus()
  }, [initialFocus])

  useEffect(() => {
    function handleKeyDown(event: KeyboardEvent) {
      if (event.key === 'Escape') {
        event.preventDefault()
        onClose()
        return
      }
      if (dialogRef.current) keepTabFocusInside(event, dialogRef.current)
    }
    document.addEventListener('keydown', handleKeyDown)
    return () => document.removeEventListener('keydown', handleKeyDown)
  }, [onClose])

  return (
    <div
      data-testid="dialog-overlay"
      className="fixed inset-0 z-50 box-border flex items-center justify-center bg-[rgba(24,24,27,0.45)] p-6"
      onMouseDown={(event) => {
        pressStartedOnOverlay.current = event.target === event.currentTarget
      }}
      onClick={(event) => {
        // Only a press that starts and ends on the backdrop closes: dragging out of a text field must not.
        if (closeOnOverlayClick && pressStartedOnOverlay.current && event.target === event.currentTarget) onClose()
        pressStartedOnOverlay.current = false
      }}
    >
      <div
        ref={dialogRef}
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        className={joinClassNames('box-border flex max-h-full w-full max-w-[560px] flex-col gap-5 rounded-[20px] bg-surface py-6 text-[14px] text-ink shadow-[0_24px_64px_rgba(0,0,0,0.18)]', popupBorderClassNames)}
      >
        <div className="flex items-center gap-3 px-6">
          {leading}
          <h2 id={titleId} className="m-0 flex-1 text-[19px] font-semibold tracking-[-0.2px]">
            {title}
          </h2>
          <button
            ref={closeButtonRef}
            type="button"
            onClick={onClose}
            aria-label={messages().deploy.close}
            className="flex size-8 cursor-pointer items-center justify-center rounded-lg border-0 bg-transparent text-muted hover:bg-chip hover:text-ink"
          >
            <Icon name="close" size={16} />
          </button>
        </div>
        <div className="flex min-h-0 flex-col gap-5 overflow-y-auto px-6">{children}</div>
        {footer && <div className="flex flex-wrap justify-end gap-2 px-6">{footer}</div>}
      </div>
    </div>
  )
}

/** Numbered guide steps inside a Connect dialog. */
export function GuideSteps({ steps }: { steps: ReactNode[] }) {
  return (
    <ol className="m-0 flex list-none flex-col gap-2 p-0">
      {steps.map((step, index) => (
        <li key={index} className="flex items-start gap-2.5 leading-normal text-body">
          <span className="flex size-6 shrink-0 items-center justify-center rounded-full bg-brand-soft text-[12px] font-semibold text-brand-strong">{index + 1}</span>
          <span className="pt-0.5">{step}</span>
        </li>
      ))}
    </ol>
  )
}

/** "Advanced (for developers)": closed unless `open`, technical words only inside. */
export function DevelopersDetails({ children, summary = messages().deploy.advancedForDevelopers, open = false }: { children: ReactNode; summary?: string; open?: boolean }) {
  return (
    <details open={open} className="rounded-xl border border-line bg-surface px-4 py-3 text-[13px] text-body">
      <summary className="cursor-pointer font-medium text-ink-2">{summary}</summary>
      <div className="mt-2 flex flex-col gap-2 leading-normal">{children}</div>
    </details>
  )
}
