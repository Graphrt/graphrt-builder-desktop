import { render, screen, within } from '@testing-library/react'
import { HelperRunsCard } from './HelperRunsCard'
import type { HelperRun } from './runAbilityEvents'

const helper = (changes: Partial<HelperRun>): HelperRun => ({ frame: 'assistant.a1[0]', agentId: 'a1', stepId: 'assistant', index: 0, status: 'finished', stepCount: 2, children: [], ...changes })

describe('HelperRunsCard', () => {
  it('lists each request for help with its status and the helpers it asked in turn', () => {
    const nested = helper({ frame: 'assistant.a1[0]/checker.a2[0]', agentId: 'a2', status: 'stopped', stepCount: 0 })
    render(<HelperRunsCard helpers={[helper({ children: [nested] }), helper({ frame: 'assistant.0f8e2c1a-5b7d-4e3f-9a10-2b3c4d5e6f70[1]', agentId: '0f8e2c1a-5b7d-4e3f-9a10-2b3c4d5e6f70', index: 1, status: 'failed' }), helper({ frame: 'report.store-total[0]', agentId: 'store-total', stepId: 'report' })]} nameOf={(agentId) => (agentId === 'a1' ? 'Stock checker' : agentId === 'a2' ? 'Price list' : agentId)} />)
    const card = screen.getByRole('region', { name: 'Help from other agents' })
    const items = within(card).getAllByRole('listitem')
    expect(items[0]).toHaveTextContent('Asked Stock checker')
    expect(items[0]).toHaveTextContent('2 steps')
    expect(items[0]).toHaveTextContent('Done')
    expect(items[1]).toHaveTextContent('Asked Price list')
    expect(items[1]).toHaveTextContent('Stopped')
    // An id the app cannot name is not shown as a name.
    expect(items[2]).toHaveTextContent('Asked Another agent')
    expect(items[2]).toHaveTextContent('Failed')
    // A workflow of an imported project, run by its name, is named as a workflow.
    expect(items[3]).toHaveTextContent('Workflow store-total')
  })

  it('shows nothing when the run asked nobody', () => {
    const { container } = render(<HelperRunsCard helpers={[]} nameOf={(agentId) => agentId} />)
    expect(container).toBeEmptyDOMElement()
  })
})
