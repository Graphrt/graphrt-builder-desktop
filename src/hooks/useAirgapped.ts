import { useEffect, useState } from 'react'
import { getHost } from '@/host'
import { fetchStudioSession, lastStudioSession, onStudioSessionChanged } from '@/host/webSession'

/**
 * Whether this Graphrt Studio runs without the internet (the server says so in `GET /session`).
 * Always false in the desktop app and until the server has answered, so nothing is hidden by guess.
 */
export function useAirgapped(): boolean {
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
  return isStudio && session?.airgapped === true
}
