import { isProjectWorkflow, looksLikeAgentId } from './runNarration'

describe('child runs of imported projects', () => {
  const nameOfHelper = (id: string) => (id === 'c5d1a2b3-0000-4000-8000-000000000001' ? 'Stock checker' : null)

  it('names a workflow linked by name as a workflow, never an agent', () => {
    expect(isProjectWorkflow({ nameOfHelper }, 'store-total')).toBe(true)
    expect(isProjectWorkflow({ nameOfHelper }, 'c5d1a2b3-0000-4000-8000-000000000001')).toBe(false)
    // An agent that was deleted still has an id, so it stays "Another agent".
    expect(isProjectWorkflow({ nameOfHelper }, '0f8e2c1a-5b7d-4e3f-9a10-2b3c4d5e6f70')).toBe(false)
    expect(looksLikeAgentId('narasi-df')).toBe(false)
  })
})
