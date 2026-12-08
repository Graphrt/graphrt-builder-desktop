import type { RunProvenance } from '@/api/runProvenanceTypes'

/** A piece of an answer: plain text, or a figure that has a source or has none. */
export type AnswerSegment =
  | { kind: 'text'; text: string }
  | { kind: 'sourced'; text: string; factIds: string[] }
  | { kind: 'unsourced'; text: string; reason: string; message: string }

interface Found {
  start: number
  end: number
  segment: Exclude<AnswerSegment, { kind: 'text' }>
}

const digit = /\d/
const wordChar = /[\p{L}\p{N}_]/u

/**
 * Whether `number` stands on its own at `start`: not inside a longer number ("2" inside "245.5" or
 * "2026") or a word ("B2"). A figure's own decimal point or thousands separator stays inside it.
 */
function standsAlone(text: string, start: number, end: number): boolean {
  const before = text[start - 1]
  if (before !== undefined && wordChar.test(before)) return false
  if (before !== undefined && (before === '.' || before === ',') && digit.test(text[start - 2] ?? '')) return false
  const after = text[end]
  if (after !== undefined && wordChar.test(after) && digit.test(text[end - 1] ?? '')) return false
  if (after !== undefined && (after === '.' || after === ',') && digit.test(text[end + 1] ?? '')) return false
  return true
}

function occurrences(text: string, number: string): Array<[number, number]> {
  const found: Array<[number, number]> = []
  if (number.length === 0) return found
  for (let from = text.indexOf(number); from !== -1; from = text.indexOf(number, from + 1)) {
    if (standsAlone(text, from, from + number.length)) found.push([from, from + number.length])
  }
  return found
}

/**
 * Cuts an answer into plain text and the figures the run's provenance speaks about. A figure is
 * looked up as the runtime wrote it down; a longer figure wins where two overlap.
 *
 * @param text - The answer (string)
 * @param provenance - The run's provenance; null leaves the text whole (RunProvenance | null)
 * @returns Segments that join back to `text` (AnswerSegment[])
 *
 * @example
 * splitAnswer('Won 2 deals (245.5 million).', provenance) // text, sourced "2", text, sourced "245.5 million", text
 */
export function splitAnswer(text: string, provenance: RunProvenance | null): AnswerSegment[] {
  if (!provenance) return [{ kind: 'text', text }]
  const found: Found[] = []
  for (const figure of provenance.sourced) {
    for (const [start, end] of occurrences(text, figure.number)) {
      found.push({ start, end, segment: { kind: 'sourced', text: figure.number, factIds: figure.factIds } })
    }
  }
  for (const figure of provenance.unsourced) {
    for (const [start, end] of occurrences(text, figure.number)) {
      found.push({ start, end, segment: { kind: 'unsourced', text: figure.number, reason: figure.reason, message: figure.message } })
    }
  }
  found.sort((left, right) => left.start - right.start || right.end - left.end)
  const segments: AnswerSegment[] = []
  let cursor = 0
  for (const figure of found) {
    if (figure.start < cursor) continue
    if (figure.start > cursor) segments.push({ kind: 'text', text: text.slice(cursor, figure.start) })
    segments.push(figure.segment)
    cursor = figure.end
  }
  if (cursor < text.length) segments.push({ kind: 'text', text: text.slice(cursor) })
  return segments
}
