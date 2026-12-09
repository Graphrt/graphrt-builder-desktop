/** Text compared without regard to spacing: a streamed paragraph may break lines elsewhere. */
function normalized(text: string): string {
  return text.replace(/\s+/g, ' ').trim()
}

/**
 * The builder's paragraphs with repeats taken out. A repair round rewrites the whole reply, so
 * its paragraph is often the drafting paragraph again, word for word (the same summary showed
 * twice on the build screen). A paragraph that says what another one already says is dropped:
 * the same text, or the start of it while it still streams. When one continues the other, the
 * longer one stays, in the place of the first.
 *
 * @param paragraphs - Paragraphs in the order shown, each with its text (T[])
 * @returns The paragraphs that say something new, in the same order (T[])
 *
 * @example
 * withoutRepeatedParagraphs([{ stage: 'drafting', text: 'It finds cafes.' }, { stage: 'repairing', text: 'It finds' }])
 * // [{ stage: 'drafting', text: 'It finds cafes.' }]
 */
export function withoutRepeatedParagraphs<T extends { text: string }>(paragraphs: T[]): T[] {
  const kept: T[] = []
  for (const paragraph of paragraphs) {
    const text = normalized(paragraph.text)
    const repeatedIndex = kept.findIndex((known) => {
      const knownText = normalized(known.text)
      return knownText.startsWith(text) || text.startsWith(knownText)
    })
    if (repeatedIndex === -1) kept.push(paragraph)
    else if (text.length > normalized(kept[repeatedIndex].text).length) kept[repeatedIndex] = paragraph
  }
  return kept
}
