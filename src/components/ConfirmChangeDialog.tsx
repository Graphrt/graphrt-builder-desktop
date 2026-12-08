import { useId, type ReactNode } from 'react'
import { Button } from '@/components/ui'

interface ConfirmChangeDialogProps {
  title: string
  /** What will happen, in words; a diff or a list may follow. */
  children: ReactNode
  confirmLabel: string
  cancelLabel: string
  onConfirm: () => void
  onCancel: () => void
  isBusy?: boolean
}

/**
 * The question before something changes or spends money: what will happen, and two buttons.
 * Clicking outside the box cancels. (`ConfirmDialog` of the admin screens is for what cannot be undone.)
 */
export function ConfirmChangeDialog({ title, children, confirmLabel, cancelLabel, onConfirm, onCancel, isBusy = false }: ConfirmChangeDialogProps) {
  const titleId = useId()
  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-labelledby={titleId}
      className="fixed inset-0 z-50 box-border flex items-center justify-center overflow-y-auto bg-[rgba(24,24,27,0.45)] p-6"
      onClick={isBusy ? undefined : onCancel}
    >
      <div className="flex w-full max-w-[520px] flex-col gap-3 rounded-2xl bg-surface p-6 shadow-xl" onClick={(event) => event.stopPropagation()}>
        <h2 id={titleId} className="m-0 text-[18px] font-semibold">
          {title}
        </h2>
        <div className="flex flex-col gap-2 leading-normal text-body">{children}</div>
        <div className="mt-1 flex flex-wrap justify-end gap-2">
          <Button variant="secondary" onClick={onCancel} disabled={isBusy}>
            {cancelLabel}
          </Button>
          <Button variant="primary" onClick={onConfirm} disabled={isBusy}>
            {confirmLabel}
          </Button>
        </div>
      </div>
    </div>
  )
}
