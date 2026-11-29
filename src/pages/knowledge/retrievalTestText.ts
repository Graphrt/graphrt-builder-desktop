/** Text helpers of the "Test retrieval" tab: finding the matched words in a passage. */

/** A run of passage text, marked when it is one of the matched words. */
export interface TextPart {
  text: string
  isMatch: boolean
}

function escapeForRegExp(text: string): string {
  return text.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')
}

/** Whole-word, case-insensitive pattern for `terms`, or null when there are none. */
function termsPattern(terms: string[]): RegExp | null {
  const words = terms.filter((term) => term.trim() !== '').map(escapeForRegExp)
  if (words.length === 0) return null
  // Longest first, so "ongkirnya" is not cut at "ongkir" when both matched.
  words.sort((first, second) => second.length - first.length)
  return new RegExp(`(?<![\\p{L}\\p{N}])(${words.join('|')})(?![\\p{L}\\p{N}])`, 'giu')
}

/**
 * Splits `text` into plain runs and matched words (whole words, any case).
 *
 * @example
 * splitMatches('Free delivery', ['delivery']) // [{ text: 'Free ', isMatch: false }, { text: 'delivery', isMatch: true }]
 */
export function splitMatches(text: string, terms: string[]): TextPart[] {
  const pattern = termsPattern(terms)
  if (!pattern) return text === '' ? [] : [{ text, isMatch: false }]
  const parts: TextPart[] = []
  let last = 0
  for (const match of text.matchAll(pattern)) {
    const start = match.index
    if (start > last) parts.push({ text: text.slice(last, start), isMatch: false })
    parts.push({ text: match[0], isMatch: true })
    last = start + match[0].length
  }
  if (last < text.length) parts.push({ text: text.slice(last), isMatch: false })
  return parts
}

/**
 * The part of a long passage shown before "Show full text": `maxChars` characters starting a little
 * before the first matched word, with "…" where text was left out.
 */
export function previewText(text: string, terms: string[], maxChars: number): string {
  if (text.length <= maxChars) return text
  const pattern = termsPattern(terms)
  const firstMatch = pattern ? (pattern.exec(text)?.index ?? 0) : 0
  const lead = Math.floor(maxChars / 4)
  const start = firstMatch > lead ? Math.min(firstMatch - lead, text.length - maxChars) : 0
  // Start and end on a space so no word is cut in half.
  const from = start === 0 ? 0 : Math.max(text.indexOf(' ', start) + 1, start)
  const cut = text.slice(from, from + maxChars)
  const lastSpace = cut.lastIndexOf(' ')
  const body = (from + maxChars < text.length && lastSpace > maxChars / 2 ? cut.slice(0, lastSpace) : cut).trim()
  return `${from > 0 ? '…' : ''}${body}${from + body.length < text.length ? '…' : ''}`
}
