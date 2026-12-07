import { render, screen } from '@testing-library/react'
import type { Run } from '@/api/types'
import { WeekValueStrip } from './WeekValueStrip'

function makeRun(status: Run['status']): Run {
  return {
    id: status,
    agentId: 'agent',
    agentVersion: 1,
    trigger: 'manual',
    status,
    startedAt: new Date().toISOString(),
    finishedAt: null,
    outputs: null,
    errorMessage: null,
    errorType: null,
    pauseReasons: null,
  }
}

describe('WeekValueStrip', () => {
  it('shows only runs done and the success rate in a week where every run failed', () => {
    render(<WeekValueStrip runs={[makeRun('failed'), makeRun('failed')]} loadError={null} />)
    expect(screen.getByText('2 failed')).toBeInTheDocument()
    expect(screen.getByText('0%')).toBeInTheDocument()
    expect(screen.queryByText('Time saved (estimate)')).not.toBeInTheDocument()
  })

  it('shows nothing before any run finished', () => {
    const { container } = render(<WeekValueStrip runs={[makeRun('running')]} loadError={null} />)
    expect(container).toBeEmptyDOMElement()
  })
})
