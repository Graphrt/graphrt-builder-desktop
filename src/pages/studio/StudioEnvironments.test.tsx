import { render, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { MemoryRouter } from 'react-router-dom'
import type { DeploymentView } from '@/api/deployTypes'
import { resetSampleAgents } from '@/api/sampleBackend/agents'
import { resetSampleDeploy, sampleDeployBackend, seedSampleDeployment } from '@/api/sampleBackend/deploy'
import { setHostKindForTests, webHost } from '@/host'
import type { DeployEnvironment } from '@/api/deployTypes'
import { sampleAgentId } from '@/routes'
import { promotionState, StudioEnvironments } from './StudioEnvironments'

/** Studio in tests: the web host, answered from the sample backend, which keeps dev and prod apart. */
function useStudioServer(canPublish = true) {
  setHostKindForTests('web')
  const calls: string[] = []
  vi.spyOn(webHost, 'invoke').mockImplementation(async (command, commandArguments = {}) => {
    const agentId = String(commandArguments.agentId ?? sampleAgentId)
    const environment = commandArguments.environment as DeployEnvironment | undefined
    calls.push(command)
    switch (command) {
      case 'studio_publish_info':
        return { team: 'insignia', provider: 'aws', region: 'ap-southeast-1', roleConfigured: true, runsKept: 30, maxRequestSeconds: 900, canPublish }
      case 'get_agent_deployment':
        return sampleDeployBackend.getAgentDeployment(agentId, environment)
      case 'refresh_agent_deployment':
        return sampleDeployBackend.refreshAgentDeployment(agentId, environment)
      case 'list_deployed_versions':
        return sampleDeployBackend.listDeployedVersions(agentId, environment)
      case 'manage_agent_deployment':
        return sampleDeployBackend.manageAgentDeployment(agentId, commandArguments.action as never, environment)
      case 'promote_agent_to_prod':
        return sampleDeployBackend.promoteAgentToProd(agentId)
      case 'list_environment_keys':
        return sampleDeployBackend.listEnvironmentKeys(agentId)
      case 'set_environment_key':
        return sampleDeployBackend.setEnvironmentKey(agentId, commandArguments.environment as DeployEnvironment, String(commandArguments.envName), (commandArguments.value as string | null) ?? null)
      default:
        throw { code: 'not_found', message: `No ${command} in this test` }
    }
  })
  vi.spyOn(webHost, 'listen').mockResolvedValue(() => {})
  return calls
}

function renderEnvironments() {
  return render(
    <MemoryRouter>
      <StudioEnvironments agentId={sampleAgentId} agentName="Maps leads to WhatsApp" />
    </MemoryRouter>,
  )
}

beforeEach(() => {
  resetSampleAgents()
  resetSampleDeploy()
})

afterEach(() => {
  setHostKindForTests(null)
  vi.restoreAllMocks()
})

describe('Dev and prod in Studio', () => {
  it('starts on dev, says prod has nothing yet and promotes what is in dev', async () => {
    seedSampleDeployment(sampleAgentId, { provider: 'aws', region: 'ap-southeast-1' }, false, undefined, 'dev')
    useStudioServer()
    renderEnvironments()
    const tabs = await screen.findByRole('tablist', { name: 'Dev and prod' })
    expect(within(tabs).getAllByRole('tab')).toHaveLength(2)
    expect(await screen.findByText('Dev is ready. Promote it to prod so your apps can use it.')).toBeInTheDocument()

    await userEvent.click(screen.getByRole('button', { name: 'Promote to prod' }))
    expect(screen.getByText(/Prod gets exactly what dev runs now/)).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Promote' }))
    expect(await screen.findByText('Prod now runs this version.')).toBeInTheDocument()
    expect(screen.getByText('grk_sample_prod_key')).toBeInTheDocument()
    // Prod is shown after the promotion, with its own Versions.
    expect(await screen.findByRole('heading', { name: 'Versions' })).toBeInTheDocument()
    expect(await sampleDeployBackend.getAgentDeployment(sampleAgentId)).not.toBeNull()
  })

  it('goes back to an earlier version in prod and leaves dev as it is', async () => {
    seedSampleDeployment(sampleAgentId, { provider: 'aws', region: 'ap-southeast-1' }, false, undefined, 'dev')
    seedSampleDeployment(sampleAgentId, { provider: 'aws', region: 'ap-southeast-1' }, false, undefined, 'prod')
    useStudioServer()
    renderEnvironments()
    await userEvent.click(await screen.findByRole('tab', { name: /Prod/ }))
    const restore = await screen.findAllByRole('button', { name: 'Restore' })
    await userEvent.click(restore[0])
    await screen.findByText('Online now')
    const prod = (await sampleDeployBackend.getAgentDeployment(sampleAgentId, 'prod')) as DeploymentView
    const dev = (await sampleDeployBackend.getAgentDeployment(sampleAgentId, 'dev')) as DeploymentView
    expect(prod.deployment.deployedVersionLabel).not.toBe('v3')
    expect(dev.deployment.deployedVersionLabel).toBe('v3')
  })

  it('offers no promotion to someone who may not publish', async () => {
    seedSampleDeployment(sampleAgentId, { provider: 'aws', region: 'ap-southeast-1' }, false, undefined, 'dev')
    useStudioServer(false)
    renderEnvironments()
    expect(await screen.findByText('Dev is ready. Promote it to prod so your apps can use it.')).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Promote to prod' })).not.toBeInTheDocument()
    expect(await screen.findByText('Only the owner or an operator can change dev and prod.')).toBeInTheDocument()
  })

  it('gives dev a key of its own and takes it away again', async () => {
    seedSampleDeployment(sampleAgentId, { provider: 'aws', region: 'ap-southeast-1' }, false, undefined, 'dev')
    useStudioServer()
    renderEnvironments()
    const keys = await screen.findByRole('region', { name: 'Keys for dev and prod' })
    expect(within(keys).getAllByText('Uses the team key')).toHaveLength(2)
    await userEvent.click(within(keys).getAllByRole('button', { name: 'Use another key' })[0])
    await userEvent.type(within(keys).getByLabelText('Key for Your OpenAI key in Dev'), 'sk-dev-only')
    await userEvent.click(within(keys).getByRole('button', { name: 'Save the key' }))
    expect(await within(keys).findByText('Has its own key')).toBeInTheDocument()
    expect(within(keys).getAllByText('Uses the team key')).toHaveLength(1)
    await userEvent.click(within(keys).getByRole('button', { name: 'Use the team key' }))
    expect(await within(keys).findAllByText('Uses the team key')).toHaveLength(2)
  })

  it('says nothing is in dev and links to publishing', async () => {
    useStudioServer()
    seedSampleDeployment(sampleAgentId, { provider: 'aws', region: 'ap-southeast-1' }, false, undefined, 'prod')
    renderEnvironments()
    await userEvent.click(await screen.findByRole('tab', { name: /Dev/ }))
    expect(screen.getByText('Nothing is in dev yet. Publish the agent to try it first.')).toBeInTheDocument()
    expect(screen.getByRole('link', { name: 'Publish to dev' })).toHaveAttribute('href', `/agents/${sampleAgentId}/online`)
  })
})

describe('promotionState', () => {
  const view = (agentVersion: number | null, status: DeploymentView['deployment']['status'] = 'working') => ({ deployment: { deployedAgentVersion: agentVersion, status } }) as DeploymentView

  it('tells what dev has that prod does not', () => {
    expect(promotionState(null, null)).toBe('nothing_in_dev')
    expect(promotionState(view(null), null)).toBe('nothing_in_dev')
    expect(promotionState(view(2, 'failed'), null)).toBe('nothing_in_dev')
    expect(promotionState(view(2), null)).toBe('first')
    expect(promotionState(view(2), view(1))).toBe('newer')
    expect(promotionState(view(2), view(2))).toBe('same')
    expect(promotionState(view(2), view(1, 'failed'))).toBe('first')
  })
})
