import type { RunProvenance } from '@/api/runProvenanceTypes'
import { splitAnswer } from './figureSegments'

const source = { node: 'totals', kind: 'code', query: null, file: 'deals.json', row: null, column: 'value', at: null }

function provenanceOf(changes: Partial<RunProvenance>): RunProvenance {
  return {
    facts: [{ id: 'won_value', label: 'Value of the deals won', value: 245500000, unit: 'IDR', source }],
    sourced: [{ number: '245.5 million', factIds: ['won_value'] }],
    unsourced: [],
    ...changes,
  }
}

describe('splitAnswer', () => {
  it('returns the text whole when the run has no provenance', () => {
    expect(splitAnswer('Won 2 deals.', null)).toEqual([{ kind: 'text', text: 'Won 2 deals.' }])
  })

  it('cuts the sourced and the unsourced figures out of the text and joins back to it', () => {
    const text = 'We won 245.5 million. 17 leads came in.'
    const segments = splitAnswer(
      text,
      provenanceOf({ unsourced: [{ number: '17', reason: 'unsourced', message: '17 has no source' }] }),
    )
    expect(segments.map((segment) => segment.kind)).toEqual(['text', 'sourced', 'text', 'unsourced', 'text'])
    expect(segments.map((segment) => segment.text).join('')).toBe(text)
  })

  it('does not take a figure from inside a longer number or a word', () => {
    const provenance = provenanceOf({ sourced: [{ number: '2', factIds: ['won_count'] }] })
    const text = 'In 2026 we had 12 deals, 2.5 wins, B2 and 245,200 more, but 2 deals closed.'
    const segments = splitAnswer(text, provenance)
    const figures = segments.filter((segment) => segment.kind === 'sourced')
    expect(figures).toHaveLength(1)
    const index = segments.findIndex((segment) => segment.kind === 'sourced')
    expect(segments[index - 1].text.endsWith('but ')).toBe(true)
  })

  it('marks every place a figure is written and keeps a longer figure over a shorter one inside it', () => {
    const provenance = provenanceOf({
      sourced: [
        { number: '2', factIds: ['won_count'] },
        { number: '2 million', factIds: ['other'] },
      ],
    })
    const segments = splitAnswer('2 million and 2 and 2.', provenance)
    expect(segments.filter((segment) => segment.kind === 'sourced').map((segment) => segment.text)).toEqual(['2 million', '2', '2'])
  })
})
