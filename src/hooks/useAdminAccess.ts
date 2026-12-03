import { useEffect, useState } from 'react'
import { getHost } from '@/host'
import { fetchStudioSession, lastStudioSession } from '@/host/webSession'

export type AdminAccess =
  /** Not known yet: Studio is asking its server who is signed in. */
  | { status: 'loading' }
  /** Not Studio, or not an owner, or the session could not be read. */
  | { status: 'hidden' }
  | { status: 'owner'; team: string }

/**
 * Whether the Admin page is for this person: Studio (the web host) and a signed-in owner of
 * the team, as `GET /session` says. Everyone else, and the desktop app, get `hidden`. Only
 * decides what is shown: the server checks the role again on every `/api/admin` call.
 */
export function useAdminAccess(): AdminAccess {
  const isStudio = getHost().kind === 'web'
  const [session, setSession] = useState(lastStudioSession())
  const [failed, setFailed] = useState(false)
  useEffect(() => {
    if (!isStudio) return
    let isCurrent = true
    fetchStudioSession().then(
      (answer) => isCurrent && setSession(answer),
      () => isCurrent && setFailed(true),
    )
    return () => {
      isCurrent = false
    }
  }, [isStudio])
  if (!isStudio || failed) return { status: 'hidden' }
  if (session === null) return { status: 'loading' }
  return session.signedIn && session.role === 'owner' ? { status: 'owner', team: session.team ?? '' } : { status: 'hidden' }
}
