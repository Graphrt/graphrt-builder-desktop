import { act, fireEvent, render, screen } from '@testing-library/react'
import type { RunProvenance } from '@/api/runProvenanceTypes'
import { AnswerFiguresNote, AnswerWithFigures, formatFactValue } from './AnswerFigures'

const provenance: RunProvenance = {
  facts: [
    {
      id: 'won_value',
      label: 'Value of the deals won',
      value: 245500000,
      unit: 'IDR',
      source: { node: 'totals', kind: 'code', query: 'sum(value) where stage = won', file: 'deals.json', row: '3', column: 'value', at: '2026-12-08T05:53:34Z' },
    },
  ],
  sourced: [{ number: '245.5 million', factIds: ['won_value'] }],
  unsourced: [{ number: '17', reason: 'unsourced', message: '17 has no source' }],
}

const text = 'We won 245.5 million. 17 leads came in.'

describe('AnswerWithFigures', () => {
  it('shows a text without provenance as it is', () => {
    render(<p>{<AnswerWithFigures text={text} provenance={null} />}</p>)
    expect(screen.getByText(text)).toBeInTheDocument()
    expect(screen.queryByRole('button')).toBeNull()
  })

  it('opens where a sourced figure comes from on click: data, column, row, step, time, then the query', () => {
    render(<p>{<AnswerWithFigures text={text} provenance={provenance} />}</p>)
    fireEvent.click(screen.getByRole('button', { name: /245\.5 million, has a source/ }))
    const card = screen.getByRole('dialog', { name: 'Where it comes from' })
    expect(card).toHaveTextContent('Value of the deals won')
    expect(card).toHaveTextContent('245,500,000 IDR')
    expect(card).toHaveTextContent('deals.json')
    expect(card).toHaveTextContent('value')
    expect(card).toHaveTextContent('totals')
    expect(card).toHaveTextContent('3')
    expect(card).toHaveTextContent('Taken')
    expect(card).toHaveTextContent('sum(value) where stage = won')
    fireEvent.keyDown(card, { key: 'Escape' })
    expect(screen.queryByRole('dialog')).toBeNull()
  })

  it('also opens on hover and closes when the pointer leaves', () => {
    vi.useFakeTimers()
    render(<p>{<AnswerWithFigures text={text} provenance={provenance} />}</p>)
    const figure = screen.getByRole('button', { name: /245\.5 million/ })
    fireEvent.mouseEnter(figure)
    expect(screen.getByRole('dialog')).toBeInTheDocument()
    fireEvent.mouseLeave(figure)
    act(() => {
      vi.advanceTimersByTime(300)
    })
    expect(screen.queryByRole('dialog')).toBeNull()
    vi.useRealTimers()
  })

  it('marks a figure without a source and says so in a card, without being a link', () => {
    render(<p>{<AnswerWithFigures text={text} provenance={provenance} />}</p>)
    fireEvent.click(screen.getByRole('button', { name: /17, has no source/ }))
    expect(screen.getByRole('dialog', { name: 'No source' })).toHaveTextContent('The agent gave no source for this figure')
  })

  it('says a figure is not the value of its cited source', () => {
    const mismatch: RunProvenance = { ...provenance, unsourced: [{ number: '17', reason: 'mismatch', message: 'm' }] }
    render(<p>{<AnswerWithFigures text={text} provenance={mismatch} />}</p>)
    fireEvent.click(screen.getByRole('button', { name: /17/ }))
    expect(screen.getByRole('dialog')).toHaveTextContent('not the value of the source')
  })
})

describe('AnswerFiguresNote', () => {
  it('explains the underline and counts the figures without a source', () => {
    render(<AnswerFiguresNote provenance={provenance} />)
    expect(screen.getByText(/Underlined figures have a source/)).toBeInTheDocument()
    expect(screen.getByText(/1 figure has no source/)).toBeInTheDocument()
  })
})

describe('formatFactValue', () => {
  it('groups a number, adds the unit and writes a text as it is', () => {
    const fact = provenance.facts[0]
    expect(formatFactValue(fact)).toBe('245,500,000 IDR')
    expect(formatFactValue({ ...fact, value: 'Q4', unit: null })).toBe('Q4')
  })
})
