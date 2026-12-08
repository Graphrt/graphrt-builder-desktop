import { useEffect, useState } from 'react'
import { Icon } from '@/components/ui'
import { getHost } from '@/host'
import { fetchStudioSession, lastStudioSession, onStudioSessionChanged } from '@/host/webSession'
import { fetchStudioTeams, type StudioTeams } from '@/host/studioTeams'
import { useT } from '@/i18n'
import { describeError } from '@/lib/agentDisplay'

type Loaded = { state: 'idle' } | { state: 'loading' } | { state: 'failed'; reason: string } | { state: 'ready'; answer: StudioTeams | null }

/** The team this Studio is, null while unknown, when nobody is signed in or outside Studio. */
function useCurrentTeam(): string | null {
  const isStudio = getHost().kind === 'web'
  const [session, setSession] = useState(lastStudioSession())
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
  return session.team ?? ''
}

/**
 * The team switcher of Graphrt Studio, in the sidebar above the sign out: the team you are in, and
 * a click opens every team you own or joined, to go to one, plus "Create a new team". Each team
 * has its own address, so a switch is a link. The list is read when the menu is opened (not on every
 * page), and a Studio that is not part of a cell, or the desktop app, shows nothing.
 */
export function SidebarTeams() {
  const t = useT().shell.nav
  const team = useCurrentTeam()
  const [open, setOpen] = useState(false)
  const [loaded, setLoaded] = useState<Loaded>({ state: 'idle' })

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

  if (team === null) return null
  // The server has no list of teams (not a cell): there is nothing to switch to.
  if (loaded.state === 'ready' && loaded.answer === null) return null
  const answer = loaded.state === 'ready' ? loaded.answer : null

  return (
    <div className="flex flex-col gap-1 px-1">
      <button
        type="button"
        aria-expanded={open}
        aria-haspopup="true"
        onClick={() => void toggle()}
        className="flex h-9 w-full cursor-pointer items-center gap-2 rounded-[10px] border-0 bg-transparent px-2.5 text-left text-[14px] text-ink hover:bg-surface"
      >
        <Icon name="user" size={16} />
        <span className="min-w-0 flex-1 truncate">{team.length > 0 ? t.teamNamed(team) : t.teams}</span>
        <Icon name="chevronDown" size={14} />
      </button>
      {open && (
        <div role="menu" aria-label={t.teams} className="flex flex-col gap-0.5 rounded-[10px] bg-surface p-1">
          {loaded.state === 'loading' && <span className="px-2 py-1.5 text-[12px] text-muted">{t.loadingTeams}</span>}
          {loaded.state === 'failed' && (
            <p role="alert" className="m-0 px-2 py-1.5 text-[12px] text-danger">
              {t.couldNotLoadTeams(loaded.reason)}
            </p>
          )}
          {answer?.teams.map((entry) => (
            <a
              key={entry.slug}
              role="menuitem"
              href={entry.url}
              aria-current={entry.current ? 'true' : undefined}
              className="flex min-h-9 items-center gap-2 rounded-[8px] px-2 py-1.5 text-[14px] text-ink no-underline hover:bg-bg"
            >
              <span className="flex w-4 shrink-0 justify-center">{entry.current && <Icon name="check" size={14} />}</span>
              <span className="min-w-0 flex-1 truncate">{entry.name}</span>
              <span className="shrink-0 text-[12px] text-muted">{entry.owner ? t.teamOwner : t.teamMember}</span>
            </a>
          ))}
          {answer?.createUrl && (
            <a
              role="menuitem"
              href={answer.createUrl}
              className="flex min-h-9 items-center gap-2 rounded-[8px] px-2 py-1.5 text-[14px] text-ink no-underline hover:bg-bg"
            >
              <span className="flex w-4 shrink-0 justify-center">
                <Icon name="plus" size={14} />
              </span>
              {t.createTeam}
            </a>
          )}
        </div>
      )}
    </div>
  )
}
