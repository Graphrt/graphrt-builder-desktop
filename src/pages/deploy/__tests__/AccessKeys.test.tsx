import { render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { resetSampleAgents } from '@/api/sampleBackend/agents'
import { resetSampleDeploy, seedSampleDeployment } from '@/api/sampleBackend/deploy'
import { sampleAgentId } from '@/routes'
import { AccessKeys } from '../AccessKeys'

beforeEach(() => {
  resetSampleAgents()
  resetSampleDeploy()
})

describe('AccessKeys', () => {
  it('shows nothing for an agent that is not on AWS', async () => {
    seedSampleDeployment(sampleAgentId, { provider: 'fly' }, false)
    const { container } = render(<AccessKeys agentId={sampleAgentId} />)
    await waitFor(() => expect(container).toBeEmptyDOMElement())
  })

  it('adds a key with a name, shows it once and turns one off without touching the others', async () => {
    const user = userEvent.setup()
    seedSampleDeployment(sampleAgentId, { provider: 'aws' }, false)
    render(<AccessKeys agentId={sampleAgentId} />)
    expect(await screen.findByText('default')).toBeInTheDocument()

    await user.type(screen.getByLabelText('Name of the key'), 'ci')
    await user.click(screen.getByRole('button', { name: 'Add a key' }))
    expect(await screen.findByText('New key ci')).toBeInTheDocument()
    expect(screen.getByText(/^grk_sample_ci_/)).toBeInTheDocument()
    expect(screen.getByText('ci')).toBeInTheDocument()
    expect(screen.getByText('default')).toBeInTheDocument()

    await user.click(screen.getAllByRole('button', { name: 'Turn off' })[1])
    expect(screen.getByText('Turn off the key ci? Apps that use it stop working at once. The other keys keep working.')).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: 'Turn off this key' }))
    await waitFor(() => expect(screen.queryByText('New key ci')).not.toBeInTheDocument())
    expect(screen.getByText('default')).toBeInTheDocument()
    // The last key cannot be turned off.
    expect(screen.getByRole('button', { name: 'Turn off' })).toBeDisabled()
  })

  it('says why a name is refused', async () => {
    const user = userEvent.setup()
    seedSampleDeployment(sampleAgentId, { provider: 'aws' }, false)
    render(<AccessKeys agentId={sampleAgentId} />)
    await screen.findByText('default')
    await user.type(screen.getByLabelText('Name of the key'), 'Bad Name')
    await user.click(screen.getByRole('button', { name: 'Add a key' }))
    expect(await screen.findByRole('alert')).toHaveTextContent('lowercase letters')
  })
})
