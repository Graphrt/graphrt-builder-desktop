import { render, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { MemoryRouter, Route, Routes } from 'react-router-dom'
import type { DeployOptions, DeploymentView } from '@/api/deployTypes'
import { parseStudioPublishInfo, type StudioPublishInfo } from '@/api/studioPublish'
import { resetSampleAgents, sampleAgentsBackend } from '@/api/sampleBackend/agents'
import { resetSampleDeploy, sampleDeployBackend, seedSampleDeployment } from '@/api/sampleBackend/deploy'
import { setHostKindForTests, webHost } from '@/host'
import { agentRoutePatterns, routePaths, sampleAgentId } from '@/routes'
import { PutOnlinePage } from '@/pages/PutOnlinePage'
import { AgentOnlinePanel } from '@/pages/deploy/AgentOnlinePanel'
import { curlExampleOf, exampleInputsOf, runsEndpointOf, studioApiAddressOf } from './StudioPublishPage'

const publishInfo: StudioPublishInfo = {
  team: 'insignia',
  provider: 'aws',
  region: 'ap-southeast-1',
  deploymentName: 'insignia-maps-leads',
  functionName: 'graphrt-insignia-maps-leads',
  roleConfigured: true,
  runsKept: 30,
  maxRequestSeconds: 900,
  canPublish: true,
}

interface ServerOptions {
  info?: Partial<StudioPublishInfo>
  deployment?: DeploymentView | null
}

/**
 * Graphrt Studio in tests: the web host, with the builder server's commands answered from the
 * sample backend (so the wizard sees the same answers the desktop sample gives).
 */
function useStudioServer({ info = {}, deployment = null }: ServerOptions = {}) {
  setHostKindForTests('web')
  const deployCalls: Array<{ agentId: string; options: DeployOptions }> = []
  const invoke = vi.spyOn(webHost, 'invoke').mockImplementation(async (command, commandArguments = {}) => {
    const agentId = String(commandArguments.agentId ?? sampleAgentId)
    switch (command) {
      case 'studio_publish_info':
        return { ...publishInfo, ...info }
      case 'get_agent':
        return sampleAgentsBackend.getAgent(agentId)
      case 'check_deploy_compatibility':
        return sampleDeployBackend.checkDeployCompatibility(agentId)
      case 'get_agent_deployment':
        return deployment
      case 'get_deploy_review':
        return sampleDeployBackend.getDeployReview(agentId, 'fly')
      case 'list_deployed_versions':
        return sampleDeployBackend.listDeployedVersions(agentId)
      case 'deploy_agent': {
        deployCalls.push({ agentId, options: commandArguments.options as DeployOptions })
        seedSampleDeployment(agentId, { provider: 'aws', url: 'https://abc123.lambda-url.ap-southeast-1.on.aws/', region: 'ap-southeast-1' })
        const view = await sampleDeployBackend.getAgentDeployment(agentId)
        return { view, apiKey: 'grk_once_1234', workflow: 'agent', memoryKept: null, memoryUnconfirmed: false }
      }
      default:
        throw { code: 'not_found', message: `No ${command} in this test` }
    }
  })
  vi.spyOn(webHost, 'listen').mockResolvedValue(() => {})
  return { invoke, deployCalls }
}

function renderWizard(path: string = routePaths.putOnline) {
  return render(
    <MemoryRouter initialEntries={[path]}>
      <Routes>
        <Route path={agentRoutePatterns.putOnline} element={<PutOnlinePage />} />
      </Routes>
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

describe('Publish as API in Studio', () => {
  it('checks, names and publishes to AWS Lambda, then shows the address, the key once and a curl', async () => {
    const { deployCalls } = useStudioServer()
    renderWizard()
    expect(await screen.findByRole('heading', { name: 'Publish as API' })).toBeInTheDocument()
    expect(screen.getByRole('heading', { name: 'Ready to publish' })).toBeInTheDocument()
    // No choice of cloud: Check, Name and access, Done.
    expect(screen.getByRole('list', { name: 'Steps' })).toHaveTextContent(/Check.*Name and access.*Done/)
    expect(screen.queryByText('Fly.io')).not.toBeInTheDocument()

    await userEvent.click(screen.getByRole('button', { name: 'Continue' }))
    const access = screen.getByRole('region', { name: 'Name and access' })
    expect(within(access).getByText('insignia-maps-leads')).toBeInTheDocument()
    expect(within(access).getByText(/Singapore \(ap-southeast-1\)/)).toBeInTheDocument()
    expect(within(access).getByText('One call can take up to 15 minutes. Longer jobs stop at that point.')).toBeInTheDocument()
    expect(within(access).getByText('Every call shows in Runs for 30 days.')).toBeInTheDocument()

    await userEvent.click(within(access).getByRole('button', { name: 'Publish' }))
    expect(await screen.findByRole('heading', { name: 'Maps leads to WhatsApp is published' })).toBeInTheDocument()
    expect(deployCalls).toEqual([{ agentId: sampleAgentId, options: expect.objectContaining({ provider: 'aws', mode: 'scale_to_zero', region: 'ap-southeast-1' }) }])
    expect(screen.getByText('https://abc123.lambda-url.ap-southeast-1.on.aws/v1/workflows/agent/runs')).toBeInTheDocument()
    expect(screen.getByText('grk_once_1234')).toBeInTheDocument()
    expect(screen.getByText(/Authorization: Bearer grk_once_1234/)).toBeInTheDocument()
    expect(screen.getByRole('link', { name: 'Open Runs' })).toHaveAttribute('href', `${routePaths.runs}?where=online`)
  })

  it('hides Publish from someone who may not publish and says who can', async () => {
    useStudioServer({ info: { canPublish: false } })
    renderWizard(`${routePaths.putOnline}?screen=review`)
    expect(await screen.findByText('Only the owner or an operator of the team can publish. Ask them to publish this agent.')).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Publish' })).not.toBeInTheDocument()
  })

  it('keeps Publish off while the server has no AWS role for the team', async () => {
    useStudioServer({ info: { roleConfigured: false } })
    renderWizard(`${routePaths.putOnline}?screen=review`)
    expect(await screen.findByText('Publishing is not set up on this Studio yet. Ask the owner of the team.')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Publish' })).toBeDisabled()
  })

  it('says the update of a published API and keeps its key', async () => {
    seedSampleDeployment(sampleAgentId, { provider: 'aws', region: 'ap-southeast-1' })
    const deployment = await sampleDeployBackend.getAgentDeployment(sampleAgentId)
    useStudioServer({ deployment })
    renderWizard(`${routePaths.putOnline}?screen=review`)
    expect(await screen.findByRole('heading', { name: 'Update the API' })).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Publish the changes' })).toBeEnabled()
  })
})

describe('Versions of a published API in Studio', () => {
  async function renderPanel(info: Partial<StudioPublishInfo> = {}) {
    seedSampleDeployment(sampleAgentId, { provider: 'aws', region: 'ap-southeast-1' })
    const view = (await sampleDeployBackend.getAgentDeployment(sampleAgentId)) as DeploymentView
    useStudioServer({ info, deployment: view })
    render(
      <MemoryRouter>
        <AgentOnlinePanel agentId={sampleAgentId} agentName="Maps leads to WhatsApp" view={view} onViewChange={() => {}} />
      </MemoryRouter>,
    )
  }

  it('lists the versions with Restore for an operator', async () => {
    await renderPanel()
    expect(await screen.findByRole('heading', { name: 'Versions' })).toBeInTheDocument()
    expect(await screen.findAllByRole('button', { name: 'Restore' })).not.toHaveLength(0)
    expect(screen.getByRole('button', { name: 'Pause' })).toBeInTheDocument()
  })

  it('shows a viewer the versions without the buttons that change the API', async () => {
    await renderPanel({ canPublish: false })
    expect(await screen.findByText('Only the owner or an operator can restore a version.')).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Restore' })).not.toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Pause' })).not.toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Make a new key' })).not.toBeInTheDocument()
  })
})

describe('studio_publish_info and the curl example', () => {
  it('reads the contract fields and refuses an answer without a team', () => {
    expect(parseStudioPublishInfo({ ...publishInfo, extra: 1 })).toEqual(publishInfo)
    expect(parseStudioPublishInfo({ team: 'insignia' })).toMatchObject({ region: 'ap-southeast-1', canPublish: false, roleConfigured: false, maxRequestSeconds: 900, runsKept: null, deploymentName: null })
    expect(parseStudioPublishInfo({ team: 'insignia', runsKept: true }).runsKept).toBe(30)
    expect(() => parseStudioPublishInfo({ region: 'ap-southeast-1' })).toThrow(/without a team/)
    expect(() => parseStudioPublishInfo(null)).toThrow()
  })

  it('fills the example call with the agent inputs', () => {
    const inputs = exampleInputsOf([
      { name: 'question', label: 'Customer question', required: true },
      { name: 'limit', label: 'Limit', required: false, inputType: 'number' },
      { name: 'tone', label: 'Tone', required: false, inputType: 'select', options: ['friendly', 'formal'] },
      { name: 'city', label: 'City', required: false, defaultValue: 'Jakarta' },
    ])
    expect(inputs).toEqual({ question: 'Customer question', limit: 1, tone: 'friendly', city: 'Jakarta' })
    expect(curlExampleOf('https://x/runs', 'grk_1', { question: "Rock'n'roll?" })).toContain(`-d '{"inputs":{"question":"Rock'\\''n'\\''roll?"}}'`)
  })

  it('puts the key in the curl only when it is shown', () => {
    expect(curlExampleOf('https://x/v1/workflows/agent/runs', 'grk_1')).toContain('Authorization: Bearer grk_1')
    expect(curlExampleOf('https://x/v1/workflows/agent/runs', null)).toContain('Authorization: Bearer $GRAPHRT_API_KEY')
  })
})

describe('the tidy address of a published agent', () => {
  it('is the team address with /api/<name>, the name without the team', () => {
    expect(studioApiAddressOf('https://insignia.studio.graphrt.com', 'insignia', 'insignia-menu-bot')).toBe('https://insignia.studio.graphrt.com/api/menu-bot')
    expect(studioApiAddressOf('https://acme-foo.studio.graphrt.com', 'acme-foo', 'acme-foo--bar')).toBe('https://acme-foo.studio.graphrt.com/api/bar')
    expect(studioApiAddressOf('https://acme.studio.graphrt.com', 'acme', 'acme-maps-leads-1a2b3c')).toBe('https://acme.studio.graphrt.com/api/maps-leads-1a2b3c')
  })

  it('is left out where the page is not on the team address, so the Function URL stays the address', () => {
    expect(studioApiAddressOf('http://localhost:5173', 'insignia', 'insignia-menu-bot')).toBeNull()
    expect(studioApiAddressOf('https://other.studio.graphrt.com', 'insignia', 'insignia-menu-bot')).toBeNull()
    expect(studioApiAddressOf('https://insignia.studio.graphrt.com', 'insignia', 'other-menu-bot')).toBeNull()
    expect(studioApiAddressOf('https://insignia.studio.graphrt.com', 'insignia', 'insignia-')).toBeNull()
  })

  it('goes in front of /v1/workflows/<workflow>/runs, the Function URL as before otherwise', () => {
    const outcome = { workflow: 'agent', view: { deployment: { url: 'https://abc123.lambda-url.ap-southeast-1.on.aws/' } } } as Parameters<typeof runsEndpointOf>[0]
    expect(runsEndpointOf(outcome, 'https://insignia.studio.graphrt.com/api/menu-bot')).toBe('https://insignia.studio.graphrt.com/api/menu-bot/v1/workflows/agent/runs')
    expect(runsEndpointOf(outcome)).toBe('https://abc123.lambda-url.ap-southeast-1.on.aws/v1/workflows/agent/runs')
  })
})
