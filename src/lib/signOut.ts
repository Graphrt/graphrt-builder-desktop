import { signOutOfCollab } from '@/api/collab'
import type { CollabStatus } from '@/api/collabTypes'
import { getHost } from '@/host'
import { signOutOfStudio } from '@/host/webSession'

/** Where Graphrt Studio shows its sign-in page: the root, which asks the server who is signed in. */
export const studioSignInPath = '/'

/** Goes to a page with a full load, so nothing of the signed-in session stays in the page. */
function goTo(path: string): void {
  window.location.assign(path)
}

/**
 * Signs the person out where they are signed in. In Graphrt Studio (the web host) that is the
 * Studio server's `POST /auth/logout`, then the browser goes to the sign-in page; the desktop
 * app signs out of the team server (`collab_sign_out`, which Studio refuses on purpose).
 *
 * @returns The new team status on the desktop, null in Studio (the page is leaving)
 * @throws Error - when the server cannot be reached or refuses
 */
export async function signOutOfAccount(navigate: (path: string) => void = goTo): Promise<CollabStatus | null> {
  if (getHost().kind === 'web') {
    await signOutOfStudio()
    navigate(studioSignInPath)
    return null
  }
  return signOutOfCollab()
}
