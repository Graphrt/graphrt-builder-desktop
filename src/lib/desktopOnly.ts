import { getHost } from '@/host'

/**
 * Plugins that need the person's own computer (local files, the microphone, a browser linked to it)
 * cannot run on the server behind Graphrt Studio. The catalog says so in `desktopOnly`; this is the
 * one place that decides whether it matters on the host the page runs on.
 */

/**
 * Why a plugin cannot be used here, in one sentence, or null when it can. Only the web host (Studio)
 * has the limit: the desktop app is the computer the plugin needs.
 *
 * @param entry - A catalog entry, or anything with its `desktopOnly`
 * @returns The reason on the web host for a plugin marked desktop only, else null
 */
export function desktopOnlyReasonHere(entry: { desktopOnly?: string | null }): string | null {
  if (getHost().kind !== 'web') return null
  const reason = entry.desktopOnly?.trim()
  return reason ? reason : null
}
