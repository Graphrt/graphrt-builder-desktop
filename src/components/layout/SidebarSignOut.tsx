import { useEffect, useState } from 'react'
import { Icon } from '@/components/ui'
import { getHost } from '@/host'
import { fetchStudioSession, lastStudioSession, onStudioSessionChanged } from '@/host/webSession'
import { useT } from '@/i18n'
import { describeError } from '@/lib/agentDisplay'
import { signOutOfAccount } from '@/lib/signOut'

/** Who is signed in to Graphrt Studio, null while unknown or when nobody is. */
function useStudioUserName(): string | null {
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
  return session.user?.name ?? session.user?.email ?? ''
}

/**
 * The way out of Graphrt Studio, always in the sidebar: who is signed in and a Sign out
 * button. The desktop app has no sign-in of its own (team sign-out lives in Settings), so it shows nothing there.
 */
export function SidebarSignOut() {
  const t = useT().shell.nav
  const name = useStudioUserName()
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  if (name === null) return null

  async function signOut() {
    setBusy(true)
    setError(null)
    try {
      await signOutOfAccount()
    } catch (signOutError) {
      setError(t.couldNotSignOut(describeError(signOutError)))
      setBusy(false)
    }
  }

  return (
    <div className="flex flex-col gap-1 px-1">
      {name.length > 0 && <span className="truncate px-1.5 text-[12px] text-muted">{t.signedInAs(name)}</span>}
      <button
        type="button"
        disabled={busy}
        onClick={() => void signOut()}
        className="flex h-9 w-full cursor-pointer items-center gap-2 rounded-[10px] border-0 bg-transparent px-2.5 text-left text-[14px] text-ink hover:bg-surface disabled:cursor-not-allowed disabled:opacity-60"
      >
        <Icon name="user" size={16} />
        {busy ? t.signingOut : t.signOut}
      </button>
      {error && (
        <p role="alert" className="m-0 px-1.5 text-[12px] text-danger">
          {error}
        </p>
      )}
    </div>
  )
}
