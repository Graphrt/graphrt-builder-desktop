import { render, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { DeployProgressView } from './DeployProgress'

const raw = 'No temporary folder: Permission denied (os error 13) at path "/tmp/.tmptpNJqQ"'

function renderFailed(onRetry = vi.fn()) {
  render(<DeployProgressView stepStates={{}} logLines={[]} errorMessage={raw} onCancel={vi.fn()} onRetry={onRetry} isCancelling={false} />)
  return onRetry
}

describe('DeployProgressView failure', () => {
  it('says what went wrong in plain words and marks the failing step', () => {
    renderFailed()
    const alert = screen.getByRole('alert')
    expect(within(alert).getByRole('heading', { name: 'It could not go online' })).toBeInTheDocument()
    expect(within(alert).getByText(/could not set aside a place/)).toBeInTheDocument()
    const steps = within(screen.getByRole('list', { name: 'Progress' })).getAllByRole('listitem')
    expect(steps.map((step) => step.getAttribute('data-step-state'))).toEqual(['failed', 'pending', 'pending', 'pending'])
    expect(within(steps[0]).getByText('Stopped here')).toBeInTheDocument()
  })

  it('keeps the exact message under Details and retries from the primary button', async () => {
    const onRetry = renderFailed()
    const alert = screen.getByRole('alert')
    expect(within(alert).getByText(raw, { exact: false, selector: 'pre' })).toBeInTheDocument()
    expect(within(alert).getByRole('button', { name: 'Copy details' })).toBeInTheDocument()
    await userEvent.click(within(alert).getByRole('button', { name: 'Try again' }))
    expect(onRetry).toHaveBeenCalledTimes(1)
  })

  it('shows a running step with its own state while it runs', () => {
    render(<DeployProgressView stepStates={{ preparing: 'done', secrets: 'running' }} logLines={[]} errorMessage={null} onCancel={vi.fn()} onRetry={vi.fn()} isCancelling={false} />)
    const steps = within(screen.getByRole('list', { name: 'Progress' })).getAllByRole('listitem')
    expect(steps.map((step) => step.getAttribute('data-step-state'))).toEqual(['done', 'running', 'pending', 'pending'])
    expect(screen.queryByRole('alert')).toBeNull()
  })
})
