import { useEffect, useId, useRef, useState, type KeyboardEvent } from 'react'
import { Icon, joinClassNames } from '@/components/ui'
import { getHost } from '@/host'
import { fetchStudioSession, lastStudioSession, onStudioSessionChanged, type StudioSession } from '@/host/webSession'
import { fetchStudioTeams, type StudioTeams } from '@/host/studioTeams'
import { useT } from '@/i18n'
import { describeError } from '@/lib/agentDisplay'
import { signOutOfAccount } from '@/lib/signOut'

type Loaded = { state: 'idle' } | { state: 'loading' } | { state: 'failed'; reason: string } | { state: 'ready'; answer: StudioTeams | null }

interface StudioAccount {
  /** The team this Studio is; empty when the session names none. */
  team: string
  /** Who is signed in (name, else email); empty when the session names nobody. */
  user: string
}

/** Who is signed in to which team, null outside Studio, while unknown, or when nobody is signed in. */
function useStudioAccount(): StudioAccount | null {
  const isStudio = getHost().kind === 'web'
  const [session, setSession] = useState<StudioSession | null>(lastStudioSession())
  useEffect(() => {
    if (!isStudio) return
    let isCurrent = true
    fetchStudioSession().then(
      (answer) => isCurrent && setSession(answer),
      () => undefined,
    )
    const unsubscribe = onStudioSessionChanged(() => isCurrent && setSession(lastStudioSession()))
    return () => {
      isCurrent = false
      unsubscribe()
    }
  }, [isStudio])
  if (!isStudio || !session?.signedIn) return null
  return { team: session.team ?? '', user: session.user?.name ?? session.user?.email ?? '' }
}

const menuItemClassNames =
  'box-border flex min-h-9 w-full cursor-pointer items-center gap-2 rounded-[8px] border-0 bg-transparent px-2 py-1.5 text-left font-[inherit] text-[13px] text-ink no-underline outline-offset-[-2px] hover:bg-selected/60 focus-visible:outline-2 focus-visible:outline-brand disabled:cursor-not-allowed disabled:opacity-60'

/** Moves focus between the items of an open menu with the arrow keys, Home and End. */
function moveFocus(menu: HTMLElement, key: string): boolean {
  const items = Array.from(menu.querySelectorAll<HTMLElement>('[role="menuitem"]:not([disabled])'))
  if (items.length === 0) return false
  const at = items.indexOf(document.activeElement as HTMLElement)
  const next =
    key === 'ArrowDown' ? items[(at + 1) % items.length] : key === 'ArrowUp' ? items[(at - 1 + items.length) % items.length] : key === 'Home' ? items[0] : key === 'End' ? items[items.length - 1] : null
  if (!next) return false
  next.focus()
  return true
}

/**
 * The bottom row of the sidebar in Graphrt Studio: the team you are in and who you are. A click
 * opens one menu with every team you own or joined (each team has its own address, so a switch is
 * a link), "Create a new team", and Sign out. The team list is read when the menu opens, not on
 * every page. A Studio that is not part of a cell has no team list and keeps only Sign out. The
 * desktop app has no sign-in of its own (team sign-out lives in Settings), so it shows nothing.
 */
export function SidebarTeams() {
  const t = useT().shell.nav
  const account = useStudioAccount()
  const [open, setOpen] = useState(false)
  const [loaded, setLoaded] = useState<Loaded>({ state: 'idle' })
  const [signingOut, setSigningOut] = useState(false)
  const [signOutError, setSignOutError] = useState<string | null>(null)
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

  async function toggle() {
    const opening = !open
    setOpen(opening)
    if (!opening || loaded.state === 'loading') return
    setLoaded({ state: 'loading' })
    try {
      setLoaded({ state: 'ready', answer: await fetchStudioTeams() })
    } catch (error) {
      setLoaded({ state: 'failed', reason: describeError(error) })
    }
  }

  async function signOut() {
    setSigningOut(true)
    setSignOutError(null)
    try {
      await signOutOfAccount()
    } catch (error) {
      setSignOutError(t.couldNotSignOut(describeError(error)))
      setSigningOut(false)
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

  function onButtonKeyDown(event: KeyboardEvent<HTMLButtonElement>) {
    if (event.key === 'Escape' && open) {
      event.preventDefault()
      setOpen(false)
      return
    }
    if (event.key === 'ArrowUp' || event.key === 'ArrowDown') {
      event.preventDefault()
      if (!open) void toggle()
      requestAnimationFrame(() => menuRef.current && moveFocus(menuRef.current, event.key === 'ArrowUp' ? 'End' : 'Home'))
    }
  }

  if (account === null) return null
  const answer = loaded.state === 'ready' ? loaded.answer : null
  const title = account.team.length > 0 ? account.team : account.user.length > 0 ? account.user : t.teams
  const subtitle = account.team.length > 0 ? account.user : ''
  const buttonLabel = account.team.length > 0 ? t.accountMenu(account.team, account.user) : t.accountMenuNoTeam(account.user)

  return (
    <div ref={wrapperRef} className="relative">
      {open && (
        <div
          ref={menuRef}
          id={menuId}
          role="menu"
          aria-label={buttonLabel}
          onKeyDown={onMenuKeyDown}
          className="absolute inset-x-0 bottom-full z-30 mb-1 box-border flex max-h-[min(420px,70vh)] flex-col gap-0.5 overflow-y-auto rounded-xl border border-solid border-line bg-surface p-1 shadow-[0_12px_32px_rgba(0,0,0,0.18)]"
        >
          {loaded.state === 'loading' && <span className="px-2 py-1.5 text-[12px] text-muted">{t.loadingTeams}</span>}
          {loaded.state === 'failed' && (
            <p role="alert" className="m-0 px-2 py-1.5 text-[12px] text-danger">
              {t.couldNotLoadTeams(loaded.reason)}
            </p>
          )}
          {answer && answer.teams.length > 0 && <span className="px-2 pb-0.5 pt-1 text-[11px] font-medium text-muted">{t.teams}</span>}
          {answer?.teams.map((entry) => (
            <a key={entry.slug} role="menuitem" href={entry.url} aria-current={entry.current ? 'true' : undefined} className={menuItemClassNames}>
              <span className="flex w-4 shrink-0 justify-center">{entry.current && <Icon name="check" size={14} />}</span>
              <span className="min-w-0 flex-1 truncate">{entry.name}</span>
              <span className="shrink-0 text-[12px] text-muted">{entry.owner ? t.teamOwner : t.teamMember}</span>
            </a>
          ))}
          {answer?.createUrl && (
            <a role="menuitem" href={answer.createUrl} className={menuItemClassNames}>
              <span className="flex w-4 shrink-0 justify-center">
                <Icon name="plus" size={14} />
              </span>
              {t.createTeam}
            </a>
          )}
          {answer && <span role="separator" className="mx-1 my-1 h-px shrink-0 bg-line" />}
          {account.user.length > 0 && <span className="truncate px-2 pt-1 text-[12px] text-muted">{t.signedInAs(account.user)}</span>}
          <button type="button" role="menuitem" disabled={signingOut} onClick={() => void signOut()} className={menuItemClassNames}>
            <span className="flex w-4 shrink-0 justify-center">
              <Icon name="arrowLeft" size={14} />
            </span>
            {signingOut ? t.signingOut : t.signOut}
          </button>
          {signOutError && (
            <p role="alert" className="m-0 px-2 py-1.5 text-[12px] text-danger">
              {signOutError}
            </p>
          )}
        </div>
      )}
      <button
        ref={buttonRef}
        type="button"
        aria-label={buttonLabel}
        aria-expanded={open}
        aria-haspopup="menu"
        aria-controls={open ? menuId : undefined}
        title={buttonLabel}
        onClick={() => void toggle()}
        onKeyDown={onButtonKeyDown}
        className={joinClassNames(
          'box-border flex min-h-10 w-full cursor-pointer items-center gap-2.5 rounded-lg border-0 bg-transparent px-2 py-1 text-left font-[inherit] text-ink outline-offset-[-2px] hover:bg-selected/60 focus-visible:outline-2 focus-visible:outline-brand',
          open && 'bg-selected/60',
        )}
      >
        <span aria-hidden="true" className="flex size-6 shrink-0 items-center justify-center rounded-[7px] bg-brand-soft text-[12px] font-semibold uppercase text-brand-strong">
          {title.slice(0, 1)}
        </span>
        <span className="flex min-w-0 flex-1 flex-col leading-tight">
          <span className="truncate text-[13px] font-medium">{title}</span>
          {subtitle && <span className="truncate text-[11px] text-muted">{subtitle}</span>}
        </span>
        <Icon name="chevronDown" size={14} className={joinClassNames('shrink-0 text-muted transition-transform motion-reduce:transition-none', open && 'rotate-180')} />
      </button>
    </div>
  )
}
