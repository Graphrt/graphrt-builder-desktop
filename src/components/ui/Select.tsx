import { useCallback, useEffect, useId, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent, type ReactNode } from 'react'
import { createPortal } from 'react-dom'
import { useT } from '@/i18n'
import { joinClassNames } from './cn'
import { Icon } from './Icon'

/** One choice of a {@link Select}. */
export interface SelectOption {
  value: string
  label: string
  /** A short line under the label (one line, cut with an ellipsis). */
  description?: string
  /** A logo or icon on the left of the label, e.g. a `ModelProviderLogo`. Decorative. */
  icon?: ReactNode
  disabled?: boolean
  /** More words the search matches besides the label and the description. */
  keywords?: string
}

/** A titled group of choices, e.g. the models of one provider. */
export interface SelectGroup {
  label: string
  options: SelectOption[]
}

interface SelectProps {
  value: string
  onChange: (value: string) => void
  /** A flat list of choices (use `groups` for grouped ones). */
  options?: SelectOption[]
  groups?: SelectGroup[]
  /** Id of the trigger, so a `<label htmlFor>` names it. */
  id?: string
  ariaLabel?: string
  ariaLabelledBy?: string
  ariaDescribedBy?: string
  disabled?: boolean
  required?: boolean
  /** Shown on the trigger when no choice matches `value`. */
  placeholder?: string
  /** Show a search box: `true`/`false`, or leave out to show it when there are more than {@link searchThreshold} choices. */
  searchable?: boolean
  /** Narrowest the popover may be in pixels, for a small trigger (a chip) whose options are long. */
  popoverMinWidth?: number
  /** Classes of the trigger (width, height, text size); they win over the defaults. */
  className?: string
}

/** More choices than this get a search box by default. */
export const searchThreshold = 8

const triggerBaseClassNames =
  'box-border flex h-10 w-full min-w-0 cursor-pointer items-center justify-between gap-2 rounded-[9px] border border-line-strong bg-surface px-3 text-left text-[14px] text-ink outline-none transition-colors hover:border-line-heavy focus-visible:border-teal focus-visible:ring-2 focus-visible:ring-teal/40 aria-expanded:border-teal disabled:cursor-not-allowed disabled:opacity-60 disabled:hover:border-line-strong'

const edgeGap = 8
const maxPopoverHeight = 320
/** A narrow trigger (a toolbar chip) still gets a popover wide enough to read. */
const minPopoverWidth = 192

interface Placement {
  left: number
  width: number
  top?: number
  bottom?: number
  maxHeight: number
}

/** Fixes the popover to the trigger: below it, or above when there is more room there; never past the window edge. */
function placeBelowOrAbove(trigger: HTMLElement, minWidth: number): Placement {
  const rect = trigger.getBoundingClientRect()
  const spaceBelow = window.innerHeight - rect.bottom - edgeGap
  const spaceAbove = rect.top - edgeGap
  const goesAbove = spaceBelow < 200 && spaceAbove > spaceBelow
  const width = Math.min(Math.max(rect.width, minWidth), window.innerWidth - 2 * edgeGap)
  const left = Math.max(edgeGap, Math.min(rect.left, window.innerWidth - width - edgeGap))
  return goesAbove
    ? { left, width, bottom: window.innerHeight - rect.top + 4, maxHeight: Math.min(maxPopoverHeight, spaceAbove - 4) }
    : { left, width, top: rect.bottom + 4, maxHeight: Math.min(maxPopoverHeight, spaceBelow - 4) }
}

function matches(option: SelectOption, query: string): boolean {
  const haystack = `${option.label} ${option.description ?? ''} ${option.keywords ?? ''}`.toLowerCase()
  return query.split(/\s+/).every((word) => haystack.includes(word))
}

/**
 * The app's one dropdown, in place of the browser's own `<select>`: a trigger with the chosen option's logo and label, and a
 * popover list under it (or above when there is no room). Options can carry a logo and a short description, be grouped,
 * and be searched when there are many. Keyboard: arrows, Home/End, Enter or Space, Esc (focus returns to the trigger), and typing jumps to
 * an option. Roles follow the ARIA combobox pattern (a `combobox` trigger and a `listbox` of `option`s).
 *
 * @example
 * <Select ariaLabel="Region" value={region} onChange={setRegion} options={[{ value: 'eu', label: 'Europe' }]} />
 */
export function Select({ value, onChange, options, groups, id, ariaLabel, ariaLabelledBy, ariaDescribedBy, disabled, required, placeholder, searchable, popoverMinWidth = minPopoverWidth, className }: SelectProps) {
  const t = useT()
  const generatedId = useId()
  const listboxId = `${generatedId}-list`
  const triggerRef = useRef<HTMLButtonElement>(null)
  const searchRef = useRef<HTMLInputElement>(null)
  const popoverRef = useRef<HTMLDivElement>(null)
  const typeAhead = useRef({ text: '', at: 0 })
  const [isOpen, setIsOpen] = useState(false)
  const [query, setQuery] = useState('')
  const [activeValue, setActiveValue] = useState<string | null>(null)
  const [placement, setPlacement] = useState<Placement | null>(null)

  const allGroups = useMemo<SelectGroup[]>(() => groups ?? [{ label: '', options: options ?? [] }], [groups, options])
  const allOptions = useMemo(() => allGroups.flatMap((group) => group.options), [allGroups])
  const hasSearch = searchable ?? allOptions.length > searchThreshold
  const normalizedQuery = query.trim().toLowerCase()
  const visibleGroups = useMemo(
    () => (normalizedQuery ? allGroups.map((group) => ({ ...group, options: group.options.filter((option) => matches(option, normalizedQuery)) })).filter((group) => group.options.length > 0) : allGroups),
    [allGroups, normalizedQuery],
  )
  const enabledOptions = useMemo(() => visibleGroups.flatMap((group) => group.options).filter((option) => !option.disabled), [visibleGroups])
  const selected = allOptions.find((option) => option.value === value)
  const optionDomId = (optionValue: string) => `${generatedId}-opt-${allOptions.findIndex((option) => option.value === optionValue)}`

  const close = useCallback((returnFocus: boolean) => {
    setIsOpen(false)
    setQuery('')
    if (returnFocus) triggerRef.current?.focus()
  }, [])

  const open = () => {
    if (disabled) return
    setActiveValue(selected && !selected.disabled ? selected.value : (allOptions.find((option) => !option.disabled)?.value ?? null))
    setIsOpen(true)
  }

  const choose = (option: SelectOption) => {
    if (option.disabled) return
    close(true)
    if (option.value !== value) onChange(option.value)
  }

  // Place the popover before paint and keep it on the trigger while the page scrolls or resizes.
  useLayoutEffect(() => {
    if (!isOpen || !triggerRef.current) return
    const trigger = triggerRef.current
    const update = () => setPlacement(placeBelowOrAbove(trigger, popoverMinWidth))
    update()
    window.addEventListener('resize', update)
    window.addEventListener('scroll', update, true)
    return () => {
      window.removeEventListener('resize', update)
      window.removeEventListener('scroll', update, true)
    }
  }, [isOpen, popoverMinWidth])

  // A click outside closes it.
  useEffect(() => {
    if (!isOpen) return
    const onPointerDown = (event: PointerEvent) => {
      const target = event.target as Node
      if (popoverRef.current?.contains(target) || triggerRef.current?.contains(target)) return
      close(false)
    }
    document.addEventListener('pointerdown', onPointerDown, true)
    return () => document.removeEventListener('pointerdown', onPointerDown, true)
  }, [isOpen, close])

  useEffect(() => {
    if (isOpen && hasSearch && placement) searchRef.current?.focus()
  }, [isOpen, hasSearch, placement])

  // Keep the active option in view while arrowing through a long list.
  useEffect(() => {
    if (!isOpen || activeValue === null) return
    document.getElementById(optionDomId(activeValue))?.scrollIntoView?.({ block: 'nearest' })
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [isOpen, activeValue])

  // The query changed: the active option must stay one of the visible ones.
  useEffect(() => {
    if (!isOpen) return
    if (!enabledOptions.some((option) => option.value === activeValue)) setActiveValue(enabledOptions[0]?.value ?? null)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [enabledOptions, isOpen])

  const move = (step: number | 'first' | 'last') => {
    if (enabledOptions.length === 0) return
    const current = enabledOptions.findIndex((option) => option.value === activeValue)
    const next = step === 'first' ? 0 : step === 'last' ? enabledOptions.length - 1 : Math.max(0, Math.min(enabledOptions.length - 1, current + step))
    setActiveValue(enabledOptions[next].value)
  }

  const jumpToTypedText = (key: string) => {
    const now = Date.now()
    const previous = now - typeAhead.current.at < 700 ? typeAhead.current.text : ''
    const text = (previous + key).toLowerCase()
    typeAhead.current = { text, at: now }
    const found = enabledOptions.find((option) => option.label.toLowerCase().startsWith(text))
    if (found) {
      if (isOpen) setActiveValue(found.value)
      else if (found.value !== value) onChange(found.value)
    }
  }

  const onKeyDown = (event: KeyboardEvent) => {
    if (disabled) return
    if (!isOpen) {
      if (event.key === 'ArrowDown' || event.key === 'ArrowUp' || event.key === 'Enter' || event.key === ' ') {
        event.preventDefault()
        open()
      } else if (event.key.length === 1 && !event.ctrlKey && !event.metaKey && !event.altKey) {
        jumpToTypedText(event.key)
      }
      return
    }
    switch (event.key) {
      case 'ArrowDown':
        event.preventDefault()
        move(1)
        break
      case 'ArrowUp':
        event.preventDefault()
        move(-1)
        break
      case 'Home':
        if (!hasSearch) {
          event.preventDefault()
          move('first')
        }
        break
      case 'End':
        if (!hasSearch) {
          event.preventDefault()
          move('last')
        }
        break
      case 'Enter':
      case ' ': {
        if (event.key === ' ' && hasSearch) break
        event.preventDefault()
        const active = enabledOptions.find((option) => option.value === activeValue)
        if (active) choose(active)
        break
      }
      case 'Escape':
        event.preventDefault()
        event.stopPropagation()
        close(true)
        break
      case 'Tab':
        close(false)
        break
      default:
        if (!hasSearch && event.key.length === 1 && !event.ctrlKey && !event.metaKey && !event.altKey) jumpToTypedText(event.key)
    }
  }

  const popover =
    isOpen && placement
      ? createPortal(
          <div
            ref={popoverRef}
            data-select-popover=""
            style={{ position: 'fixed', left: placement.left, width: placement.width, top: placement.top, bottom: placement.bottom, maxHeight: placement.maxHeight, zIndex: 100 }}
            className="flex flex-col overflow-hidden rounded-[10px] border border-line-strong bg-surface shadow-[0_8px_24px_rgba(0,0,0,0.14)]"
          >
            {hasSearch && (
              <div className="shrink-0 border-b border-line p-1.5">
                <input
                  ref={searchRef}
                  type="text"
                  role="searchbox"
                  aria-label={t.common.search}
                  aria-controls={listboxId}
                  aria-activedescendant={activeValue !== null ? optionDomId(activeValue) : undefined}
                  placeholder={t.common.search}
                  value={query}
                  onChange={(event) => setQuery(event.target.value)}
                  onKeyDown={onKeyDown}
                  className="box-border h-8 w-full rounded-lg border border-line-strong bg-subtle px-2.5 text-[13px] text-ink outline-none placeholder:text-faint focus:border-teal"
                />
              </div>
            )}
            <div id={listboxId} role="listbox" aria-label={ariaLabel} aria-labelledby={ariaLabel ? undefined : ariaLabelledBy} onPointerDown={(event) => event.preventDefault()} className="min-h-0 flex-1 overflow-y-auto p-1">
              {enabledOptions.length === 0 && visibleGroups.length === 0 && <p className="px-2.5 py-2 text-[13px] text-muted">{t.common.noMatches}</p>}
              {visibleGroups.map((group, groupIndex) => (
                <div key={`${group.label}-${groupIndex}`} role={group.label ? 'group' : 'presentation'} aria-label={group.label || undefined}>
                  {group.label && <div className="truncate px-2.5 pb-1 pt-2 text-[11px] font-semibold uppercase tracking-wide text-muted">{group.label}</div>}
                  {group.options.map((option) => {
                    const isSelected = option.value === value
                    const isActive = option.value === activeValue
                    return (
                      <div
                        key={option.value}
                        id={optionDomId(option.value)}
                        role="option"
                        aria-selected={isSelected}
                        aria-disabled={option.disabled || undefined}
                        data-value={option.value}
                        onPointerDown={(event) => event.preventDefault()}
                        onClick={() => choose(option)}
                        onPointerMove={() => !option.disabled && !isActive && setActiveValue(option.value)}
                        className={joinClassNames(
                          'flex min-h-8 cursor-pointer items-center gap-2 rounded-lg px-2.5 py-1.5 text-[14px] text-ink',
                          isActive && 'bg-selected',
                          isSelected && 'font-medium',
                          option.disabled && 'cursor-not-allowed opacity-50',
                        )}
                      >
                        {option.icon && <span className="flex shrink-0 items-center">{option.icon}</span>}
                        <span className="flex min-w-0 flex-1 flex-col">
                          <span data-select-label="" className="truncate">{option.label}</span>
                          {option.description && <span className="truncate text-[12px] font-normal text-muted">{option.description}</span>}
                        </span>
                        {isSelected && <Icon name="check" size={14} className="shrink-0 text-brand" />}
                      </div>
                    )
                  })}
                </div>
              ))}
            </div>
          </div>,
          // Inside an open dialog the list must stay in the dialog's subtree, or a screen reader treats it as outside the modal.
          triggerRef.current?.closest('[aria-modal="true"]') ?? document.body,
        )
      : null

  return (
    <>
      <button
        ref={triggerRef}
        id={id}
        type="button"
        role="combobox"
        aria-haspopup="listbox"
        aria-expanded={isOpen}
        aria-controls={isOpen ? listboxId : undefined}
        aria-activedescendant={isOpen && !hasSearch && activeValue !== null ? optionDomId(activeValue) : undefined}
        aria-label={ariaLabel}
        aria-labelledby={ariaLabel ? undefined : ariaLabelledBy}
        aria-describedby={ariaDescribedBy}
        aria-required={required || undefined}
        data-value={value}
        disabled={disabled}
        onClick={() => (isOpen ? close(false) : open())}
        onKeyDown={onKeyDown}
        className={joinClassNames(triggerBaseClassNames, className)}
      >
        <span className="flex min-w-0 flex-1 items-center gap-2">
          {selected?.icon && <span className="flex shrink-0 items-center">{selected.icon}</span>}
          <span className={joinClassNames('min-w-0 flex-1 truncate', !selected && 'opacity-70')}>{selected ? selected.label : (placeholder ?? t.common.choose)}</span>
        </span>
        <Icon name="chevronDown" size={14} className={joinClassNames('shrink-0 opacity-60 transition-transform', isOpen && 'rotate-180')} />
      </button>
      {popover}
    </>
  )
}
