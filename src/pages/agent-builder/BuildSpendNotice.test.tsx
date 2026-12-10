import { fireEvent, render, screen } from '@testing-library/react'
import * as builderApi from '@/api/builder'
import { applyBuildProgress } from './useAgentBuild'
import { BuildSpendNotice } from './BuildSpendNotice'

describe('what a build spends', () => {
  afterEach(() => vi.restoreAllMocks())

  it('shows nothing before a call is counted', () => {
    const { container } = render(<BuildSpendNotice spend={{ spentIdr: 0, limitIdr: 75000 }} />)
    expect(container).toBeEmptyDOMElement()
    render(<BuildSpendNotice spend={null} />)
  })

  it('shows the spend against the limit on one line', () => {
    render(<BuildSpendNotice spend={{ spentIdr: 38250, limitIdr: 75000 }} />)
    expect(screen.getByText(/Rp 38\.250.*Rp 75\.000/)).toBeInTheDocument()
    expect(screen.queryByRole('alert')).not.toBeInTheDocument()
  })

  it('asks before spending more and sends the answer once', () => {
    const answer = vi.spyOn(builderApi, 'answerBuildSpend').mockResolvedValue(true)
    render(<BuildSpendNotice spend={{ spentIdr: 44000, limitIdr: 75000, question: { id: 'q1', uptoIdr: 75000, aboveIdr: 50000 } }} />)
    const card = screen.getByRole('alert')
    expect(card).toHaveTextContent('Rp 50.000')
    expect(card).toHaveTextContent('Rp 75.000')
    fireEvent.click(screen.getByRole('button', { name: 'Stop here' }))
    expect(answer).toHaveBeenCalledWith('q1', false)
    expect(screen.queryByRole('button', { name: 'Go on' })).not.toBeInTheDocument()
  })

  it('keeps the last spend when a progress update carries none', () => {
    const initial = {
      runningItemIndex: 0,
      stageMessages: {},
      draft: null,
      draftStage: null,
      explanations: {},
      builtAgent: null,
      buildError: null,
      asksFirst: false,
      spend: null,
    }
    const counted = applyBuildProgress(initial, { stage: 'drafting', message: 'Drafting', spend: { spentIdr: 13600, limitIdr: 75000 } })
    expect(counted.spend?.spentIdr).toBe(13600)
    const next = applyBuildProgress(counted, { stage: 'repairing', message: 'Fixing' })
    expect(next.spend?.spentIdr).toBe(13600)
  })
})
