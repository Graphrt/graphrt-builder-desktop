import { fireEvent, render, renderHook, screen, waitFor } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import type { RunProvenance } from '@/api/runProvenanceTypes'
import type { PendingApproval } from '@/api/runReviewTypes'
import { sampleRunProvenanceBackend } from '@/api/sampleBackend/runProvenance'
import { ApprovalFigures, approvalTexts, useApprovalProvenance } from './approvalFigures'

function buildApproval(changes: Partial<PendingApproval> = {}): PendingApproval {
  return {
    id: 'send',
    kind: 'form',
    nodeId: 'send',
    frame: '',
    resumeKey: 'send',
    stepTitle: 'Send the summary',
    prompt: 'Send this summary to the sales manager?',
    fields: [{ name: 'message', label: 'Message', fieldType: 'paragraph', required: true, defaultValue: 'We won 245.5 million from 3 deals. 17 leads came in.' }],
    actions: [{ id: 'send', title: 'Send' }],
    timeoutMs: null,
    expiresAt: null,
    onTimeout: null,
    toolCall: null,
    card: null,
    container: null,
    ...changes,
  }
}

const provenance: RunProvenance = {
  facts: [
    {
      id: 'won_value',
      label: 'Value of the deals won',
      value: 245500000,
      unit: 'IDR',
      source: { node: 'totals', kind: 'code', query: 'sum(value) where stage = won', file: 'deals.json', row: null, column: 'value', at: null },
    },
  ],
  sourced: [{ number: '245.5 million', factIds: ['won_value'] }],
  unsourced: [{ number: '17', reason: 'unsourced', message: '17 has no source' }],
}

describe('approvalTexts', () => {
  it('lists the prompt and the text its fields start with, without empty ones', () => {
    expect(approvalTexts(buildApproval())).toEqual(['Send this summary to the sales manager?', 'We won 245.5 million from 3 deals. 17 leads came in.'])
    expect(approvalTexts(buildApproval({ prompt: null, fields: [] }))).toEqual([])
  })
})

describe('ApprovalFigures', () => {
  it('underlines the figures of the text the agent wrote, with the same cards and a link to the step', () => {
    render(
      <MemoryRouter>
        <ApprovalFigures approval={buildApproval()} provenance={provenance} agentId="crm" />
      </MemoryRouter>,
    )
    expect(screen.getByRole('region', { name: 'Figures in this question and where they come from' })).toBeInTheDocument()
    expect(screen.getByText(/1 figure has no source/)).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: /245\.5 million, has a source/ }))
    expect(screen.getByRole('dialog', { name: 'Where it comes from' })).toHaveTextContent('sum(value) where stage = won')
    expect(screen.getByRole('link', { name: 'Open the step on the canvas' })).toHaveAttribute('href', '/agents/crm/steps?tab=nodes&node=totals')
  })

  it('shows nothing without a trace, or when the text holds no figure the run knows', () => {
    const { container, rerender } = render(
      <MemoryRouter>
        <ApprovalFigures approval={buildApproval()} provenance={null} agentId="crm" />
      </MemoryRouter>,
    )
    expect(container).toBeEmptyDOMElement()
    rerender(
      <MemoryRouter>
        <ApprovalFigures approval={buildApproval({ fields: [], prompt: 'Send it?' })} provenance={provenance} agentId="crm" />
      </MemoryRouter>,
    )
    expect(container).toBeEmptyDOMElement()
  })
})

describe('useApprovalProvenance', () => {
  afterEach(() => {
    vi.restoreAllMocks()
  })

  it('reads the trace of the run once for the text of its question', async () => {
    const read = vi.spyOn(sampleRunProvenanceBackend, 'getRunProvenance').mockResolvedValue(provenance)
    const approval = buildApproval()
    const { result } = renderHook(() => useApprovalProvenance('run-1', approval))
    await waitFor(() => expect(result.current).toEqual(provenance))
    expect(read).toHaveBeenCalledTimes(1)
    expect(read).toHaveBeenCalledWith('run-1', 'Send this summary to the sales manager?\n\nWe won 245.5 million from 3 deals. 17 leads came in.')
  })

  it('goes without sources when the trace cannot be read', async () => {
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => undefined)
    const read = vi.spyOn(sampleRunProvenanceBackend, 'getRunProvenance').mockRejectedValue(new Error('broken events'))
    const approval = buildApproval()
    const { result } = renderHook(() => useApprovalProvenance('run-1', approval))
    await waitFor(() => expect(warn).toHaveBeenCalled())
    expect(read).toHaveBeenCalled()
    expect(result.current).toBeNull()
  })
})
