import { useEffect, useId, useRef, useState, type KeyboardEvent, type ReactNode } from 'react'
import { useInRouterContext, useLocation } from 'react-router-dom'
import { canOpenGithubIssue, getProblemReportDetails, openProblemReport, reportProduct } from '@/api/problemReport'
import { Icon, joinClassNames, type IconName } from '@/components/ui'
import { describeError } from '@/lib/agentDisplay'
import { SUPPORT_EMAIL, currentScreen, reportLines, screenPattern, type ProblemReportContext, type ReportChannel } from '@/lib/reportProblem'
import { useT } from '@/i18n'

/**
 * How the button looks where it is placed:
 * - `nav`: a row of the sidebar, like Settings below it
 * - `button`: a bordered secondary button (About, the error screen, a failed run)
 * - `link`: a small text button (the notice after a crash)
 */
export type ReportProblemAppearance = 'nav' | 'button' | 'link'

export interface ReportProblemProps {
  appearance: ReportProblemAppearance
  /** The id of a local crash report, from the notice after a crash. */
  crashReportId?: string
  /** Which side the menu opens on; the sidebar and the crash notice sit at the bottom of the window. */
  menuPlacement?: 'above' | 'below'
  /**
   * Offer a public GitHub issue too (desktop only). The crash notice keeps its own "Open a GitHub
   * issue" with the scrubbed report instead.
   */
  withGithubIssue?: boolean
  className?: string
}

const triggerClassNames: Record<ReportProblemAppearance, string> = {
  nav: joinClassNames(
    'group box-border flex w-full cursor-pointer items-center gap-2.5 rounded-lg border-0 bg-transparent px-2.5 text-left font-[inherit] text-[14px] font-medium !text-ink-2 outline-offset-[-2px] hover:bg-selected/60 focus-visible:outline-2 focus-visible:outline-brand',
    'h-8 max-md:h-10 pointer-coarse:h-10',
  ),
  button:
    'box-border inline-flex h-[34px] cursor-pointer items-center gap-2 rounded-lg border border-solid border-line-strong bg-surface px-3 font-sans text-[13px] font-medium text-ink hover:bg-selected/60 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-brand',
  link: 'inline-flex cursor-pointer items-center gap-1 rounded-lg border-0 bg-transparent px-2 py-1 font-sans text-[13px] font-semibold text-brand hover:bg-brand-tint hover:text-brand-strong',
}

const menuItemClassNames =
  'box-border flex w-full cursor-pointer items-start gap-2.5 rounded-[8px] border-0 bg-transparent px-2 py-2 text-left font-sans text-ink outline-offset-[-2px] hover:bg-selected/60 focus-visible:outline-2 focus-visible:outline-brand'

type Outcome = { kind: 'copied' } | { kind: 'error'; message: string }

interface MenuChoice {
  key: ReportChannel | 'copy'
  icon: IconName
  title: string
  hint: string
  warning?: boolean
}

function MenuItem({ choice, onChoose }: { choice: MenuChoice; onChoose: () => void }) {
  return (
    <button type="button" role="menuitem" onClick={onChoose} className={menuItemClassNames} data-report-choice={choice.key}>
      <Icon name={choice.icon} size={15} className="mt-0.5 shrink-0 text-muted" />
      <span className="flex min-w-0 flex-col gap-0.5">
        <span className="text-[13px] font-medium">{choice.title}</span>
        <span className={joinClassNames('text-[12px] leading-snug', choice.warning ? 'text-amber-strong' : 'text-muted')}>{choice.hint}</span>
      </span>
    </button>
  )
}

function moveFocus(menu: HTMLElement, key: string): boolean {
  const items = Array.from(menu.querySelectorAll<HTMLElement>('[role="menuitem"]'))
  if (items.length === 0) return false
  const at = items.indexOf(document.activeElement as HTMLElement)
  const next =
    key === 'ArrowDown' ? items[(at + 1) % items.length] : key === 'ArrowUp' ? items[(at - 1 + items.length) % items.length] : key === 'Home' ? items[0] : key === 'End' ? items[items.length - 1] : null
  if (!next) return false
  next.focus()
  return true
}

/**
 * "Report a problem": one button with a small menu. The report form of the Graphrt console opens in
 * the browser with the app version, the system and the screen after `#`; without a Graphrt account
 * an email to support opens instead; without internet the details are copied; in the desktop app a
 * public GitHub issue is the last choice. The app itself sends nothing. The screen is the route
 * pattern of the page open at the click (never its address), read then so it is always current.
 */
export function ReportProblem(props: ReportProblemProps) {
  // The error screen is drawn outside the router: there the screen comes from the address.
  return useInRouterContext() ? <RoutedReportProblem {...props} /> : <ReportProblemMenu {...props} screen={currentScreen} />
}

function RoutedReportProblem(props: ReportProblemProps) {
  const location = useLocation()
  return <ReportProblemMenu {...props} screen={() => screenPattern(location.pathname)} />
}

function ReportProblemMenu({
  appearance,
  crashReportId,
  menuPlacement = 'below',
  withGithubIssue = true,
  className,
  screen: readScreen,
}: ReportProblemProps & { screen: () => string | null }) {
  const t = useT().reportProblem
  const [open, setOpen] = useState(false)
  const [outcome, setOutcome] = useState<Outcome | null>(null)
  const wrapperRef = useRef<HTMLDivElement>(null)
  const buttonRef = useRef<HTMLButtonElement>(null)
  const menuRef = useRef<HTMLDivElement>(null)
  const menuId = useId()

  useEffect(() => {
    if (!open) return
    const closeOnOutsideClick = (event: MouseEvent) => {
      if (!wrapperRef.current?.contains(event.target as Node)) setOpen(false)
    }
    document.addEventListener('mousedown', closeOnOutsideClick)
    return () => document.removeEventListener('mousedown', closeOnOutsideClick)
  }, [open])

  function reportContext(): ProblemReportContext {
    const context: ProblemReportContext = {}
    const screen = readScreen()
    if (screen) context.screen = screen
    if (crashReportId) context.crashReportId = crashReportId
    return context
  }

  async function choose(key: MenuChoice['key']) {
    setOpen(false)
    setOutcome(null)
    try {
      if (key === 'copy') {
        const details = await getProblemReportDetails(reportContext())
        const text = [t.detailsTitle, ...reportLines(details.fields, t), '', `${t.formLabel}: ${details.formUrl}`, `${t.emailLabel}: ${details.supportEmail}`].join('\n')
        if (!navigator.clipboard) throw new Error('no clipboard')
        await navigator.clipboard.writeText(text)
        setOutcome({ kind: 'copied' })
      } else {
        await openProblemReport(reportContext(), key)
      }
    } catch (error) {
      const reason = describeError(error)
      setOutcome({ kind: 'error', message: key === 'copy' ? t.couldNotCopy(reason) : t.couldNotOpen(reason) })
    }
  }

  function onMenuKeyDown(event: KeyboardEvent<HTMLDivElement>) {
    if (event.key === 'Escape') {
      event.preventDefault()
      setOpen(false)
      buttonRef.current?.focus()
      return
    }
    if (menuRef.current && moveFocus(menuRef.current, event.key)) event.preventDefault()
  }

  function toggle() {
    const opening = !open
    setOpen(opening)
    if (opening) requestAnimationFrame(() => menuRef.current && moveFocus(menuRef.current, 'Home'))
  }

  const choices: MenuChoice[] = [
    { key: 'form', icon: 'link', title: t.openForm, hint: reportProduct() === 'studio' ? t.openFormHintStudio : t.openFormHint },
    { key: 'email', icon: 'send', title: t.sendEmail, hint: t.sendEmailHint(SUPPORT_EMAIL) },
    { key: 'copy', icon: 'file', title: t.copyDetails, hint: t.copyDetailsHint },
  ]
  if (withGithubIssue && canOpenGithubIssue()) choices.push({ key: 'github_issue', icon: 'info', title: t.githubIssue, hint: t.githubIssueHint, warning: true })

  let label: ReactNode = t.button
  if (appearance === 'nav') {
    label = (
      <span className="flex min-w-0 items-center gap-2.5">
        <Icon name="alert" size={17} strokeWidth={1.75} className="shrink-0 text-muted group-hover:text-ink-2" />
        <span className="truncate">{t.button}</span>
      </span>
    )
  }

  return (
    <div ref={wrapperRef} className={joinClassNames('relative', appearance === 'nav' ? 'flex flex-col' : 'inline-flex flex-col items-start', className)}>
      {open && (
        <div
          ref={menuRef}
          id={menuId}
          role="menu"
          aria-label={t.menuLabel}
          onKeyDown={onMenuKeyDown}
          className={joinClassNames(
            'absolute z-40 box-border flex w-[min(300px,calc(100vw-24px))] flex-col gap-0.5 rounded-xl border border-solid border-line bg-surface p-1 text-left shadow-[0_12px_32px_rgba(0,0,0,0.18)]',
            menuPlacement === 'above' ? 'bottom-full mb-1' : 'top-full mt-1',
            appearance === 'link' ? 'right-0' : 'left-0',
          )}
        >
          {choices.map((choice) => (
            <MenuItem key={choice.key} choice={choice} onChoose={() => void choose(choice.key)} />
          ))}
          <p className="m-0 border-0 border-t border-solid border-line px-2 pb-1 pt-2 text-[11px] leading-snug text-muted">{t.nothingSent}</p>
        </div>
      )}
      <button
        ref={buttonRef}
        type="button"
        aria-expanded={open}
        aria-haspopup="menu"
        aria-controls={open ? menuId : undefined}
        onClick={toggle}
        className={joinClassNames(triggerClassNames[appearance], open && appearance === 'nav' && 'bg-selected/60')}
      >
        {label}
      </button>
      {outcome && (
        <p role={outcome.kind === 'error' ? 'alert' : 'status'} className={joinClassNames('m-0 px-2.5 pt-1 text-[12px]', outcome.kind === 'error' ? 'text-danger' : 'text-ok-strong')}>
          {outcome.kind === 'copied' ? t.copied : outcome.message}
        </p>
      )}
    </div>
  )
}
