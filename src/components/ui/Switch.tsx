import { joinClassNames } from './cn'

interface SwitchProps {
  checked: boolean
  onChange: (checked: boolean) => void
  /** Accessible name; the visible On/Off text is not part of it. */
  ariaLabel: string
  disabled?: boolean
  className?: string
}

/**
 * On/off switch (a button with `role="switch"`). Teal track when on, grey when off, so the state reads
 * without colour alone: the knob sits on the right when on and on the left when off.
 *
 * @example
 * <Switch checked={enabled} onChange={setEnabled} ariaLabel="Morning digest" />
 */
export function Switch({ checked, onChange, ariaLabel, disabled, className }: SwitchProps) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={ariaLabel}
      disabled={disabled}
      onClick={() => onChange(!checked)}
      className={joinClassNames(
        'relative inline-flex h-5 w-9 shrink-0 cursor-pointer items-center rounded-full border-0 p-0 transition-colors disabled:cursor-not-allowed disabled:opacity-50',
        checked ? 'bg-teal' : 'bg-line-heavy',
        className,
      )}
    >
      <span
        aria-hidden="true"
        className={joinClassNames('absolute left-0.5 size-4 rounded-full bg-surface shadow-sm transition-transform', checked ? 'translate-x-4' : 'translate-x-0')}
      />
    </button>
  )
}
