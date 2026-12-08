import { render, screen } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { ScheduleEmptyState } from '../scheduler/ScheduleEmptyState'

function renderEmptyState(props: Parameters<typeof ScheduleEmptyState>[0]) {
  return render(
    <MemoryRouter>
      <ScheduleEmptyState {...props} />
    </MemoryRouter>,
  )
}

describe('ScheduleEmptyState', () => {
  it('explains there are no triggers and offers New trigger', () => {
    renderEmptyState({ kind: 'noTriggers' })
    expect(screen.getByText('No triggers yet')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'New trigger' })).toBeInTheDocument()
  })

  it('says no runs fall in the week or the day', () => {
    const { unmount } = renderEmptyState({ kind: 'noRuns', scope: 'week', compact: true })
    expect(screen.getByText('No runs this week')).toBeInTheDocument()
    unmount()
    renderEmptyState({ kind: 'noRuns', scope: 'day', compact: true })
    expect(screen.getByText('No runs on this day')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'New trigger' })).toBeInTheDocument()
  })
})
