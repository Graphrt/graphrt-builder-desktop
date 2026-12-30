import { cleanup, render, screen } from '@testing-library/react'
import { setLocale } from '@/i18n'
import type { RunBudget } from '@/api/runSummaryTypes'
import { RunBudgetCard } from './RunBudgetCard'

const budget = (changes: Partial<RunBudget> = {}): RunBudget => ({
  tokensUsed: 12_400,
  estimatedCostMicros: 3_100,
  pricedCostMicros: 3_100,
  unpricedModels: [],
  limit: { maxTotalTokens: null, maxCostMicros: null },
  limitReached: false,
  ...changes,
})

describe('RunBudgetCard', () => {
  it('shows what the run used without a limit', () => {
    render(<RunBudgetCard budget={budget()} />)
    const card = screen.getByRole('region', { name: 'Spending' })
    expect(card).toHaveTextContent('12,400 tokens')
    expect(card).toHaveTextContent('about $0.0031')
    expect(card).toHaveTextContent('No spending limit')
  })

  it('shows the use against the limit and says when the limit stopped the run', () => {
    render(<RunBudgetCard budget={budget({ limit: { maxTotalTokens: 20_000, maxCostMicros: 50_000 }, limitReached: true })} />)
    const card = screen.getByRole('region', { name: 'Spending' })
    expect(card).toHaveTextContent('12,400 of 20,000 tokens')
    expect(card).toHaveTextContent('about $0.0031 of $0.05')
    expect(card).not.toHaveTextContent('No spending limit')
    expect(screen.getByRole('status')).toHaveTextContent('Stopped at the spending limit')
  })

  it('says when the cost of a model is unknown', () => {
    render(<RunBudgetCard budget={budget({ estimatedCostMicros: null, pricedCostMicros: 0 })} />)
    expect(screen.getByRole('region', { name: 'Spending' })).toHaveTextContent('cost not known')
  })

  it('never shows $0.00 for a model without a known price, in English and Indonesian', () => {
    const deepseek = budget({ estimatedCostMicros: null, pricedCostMicros: 0, unpricedModels: ['deepseek-flash'] })
    const { unmount } = render(<RunBudgetCard budget={deepseek} />)
    const card = screen.getByRole('region', { name: 'Spending' })
    expect(card).toHaveTextContent('cost not known (no price for deepseek-flash)')
    expect(card).not.toHaveTextContent('$')
    unmount()
    setLocale('id')
    render(<RunBudgetCard budget={deepseek} />)
    const kartu = screen.getByRole('region', { name: 'Pemakaian' })
    expect(kartu).toHaveTextContent('biaya belum diketahui (harga deepseek-flash belum diketahui)')
    expect(kartu).not.toHaveTextContent('$')
  })

  it('does not show the known part of a mixed run as its whole cost', () => {
    const mixed = budget({ estimatedCostMicros: null, pricedCostMicros: 750, unpricedModels: ['deepseek-flash', 'my-gpt'] })
    const { unmount } = render(<RunBudgetCard budget={mixed} />)
    expect(screen.getByRole('region', { name: 'Spending' })).toHaveTextContent('about $0.0008 plus deepseek-flash, my-gpt, whose price is not known')
    unmount()
    render(<RunBudgetCard budget={{ ...mixed, limit: { maxTotalTokens: null, maxCostMicros: 50_000 } }} />)
    expect(screen.getByRole('region', { name: 'Spending' })).toHaveTextContent('about $0.0008 of $0.05, plus deepseek-flash, my-gpt, whose price is not known')
    cleanup()
    setLocale('id')
    render(<RunBudgetCard budget={mixed} />)
    expect(screen.getByRole('region', { name: 'Pemakaian' })).toHaveTextContent('sekitar $0,0008 ditambah biaya deepseek-flash, my-gpt yang harganya belum diketahui')
  })

  it('shows nothing for a run without models or limit, and says when it could not be worked out', () => {
    const { container, rerender } = render(<RunBudgetCard budget={budget({ tokensUsed: 0 })} />)
    expect(container).toBeEmptyDOMElement()
    rerender(<RunBudgetCard budget={null} isUnavailable />)
    expect(screen.getByText('What this run spent could not be worked out.')).toBeInTheDocument()
  })
})
