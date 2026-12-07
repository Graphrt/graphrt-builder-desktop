import { useEffect, useState } from 'react'
import { getHost } from '@/host'
import { fetchStudioSession, lastStudioSession, type StudioSession } from '@/host/webSession'

/** The role of the signed-in person in Studio; null in the desktop app and until the server has said. */
export function useStudioRole(): StudioSession['role'] | null {
  const isStudio = getHost().kind === 'web'
  const [session, setSession] = useState(lastStudioSession())
  useEffect(() => {
    if (!isStudio) return
    let isCurrent = true
    fetchStudioSession().then(
      (answer) => isCurrent && setSession(answer),
      () => undefined,
    )
    return () => {
      isCurrent = false
    }
  }, [isStudio])
  return isStudio && session?.signedIn ? (session.role ?? 'viewer') : null
}
