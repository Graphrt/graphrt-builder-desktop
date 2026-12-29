import type { RequestOrigin } from '@/api/types'

/** How many words in a row a sent message must share with the prefilled request to still count as the app's. */
export const SHARED_WORDS = 4

function words(text: string): string[] {
  return text
    .toLowerCase()
    .split(/\s+/)
    .map((word) => word.replace(/^[^\p{L}\p{N}]+|[^\p{L}\p{N}]+$/gu, ''))
    .filter((word) => word.length > 0)
}

/**
 * Who wrote a chat message, decided when it is sent. A message that still holds a run of
 * {@link SHARED_WORDS} words of the text the app put in the box (all of it when that text is shorter)
 * is the app's: it can quote the error of a run, so it never reaches the plugin search on the server.
 * Anything else is typed, also when the person typed over the whole prefilled text.
 *
 * @param text - The message as it is sent
 * @param prefill - What the app put in the box since the last message was sent, or null
 */
export function originOf(text: string, prefill: string | null): RequestOrigin {
  if (!prefill) return 'typed'
  const sent = words(text)
  const filled = words(prefill)
  if (filled.length === 0) return 'typed'
  const size = Math.min(SHARED_WORDS, filled.length)
  const runs = new Set<string>()
  for (let start = 0; start + size <= filled.length; start++) runs.add(filled.slice(start, start + size).join(' '))
  for (let start = 0; start + size <= sent.length; start++) {
    if (runs.has(sent.slice(start, start + size).join(' '))) return 'generated'
  }
  return 'typed'
}
