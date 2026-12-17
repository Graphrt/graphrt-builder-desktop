import { fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { MemoryRouter, Route, Routes } from 'react-router-dom'
import type { DeployOptions, DeploymentView } from '@/api/deployTypes'
import { exportAgentFile, pickAgentFileSavePath } from '@/api/deploy'
import { parseStudioPublishInfo, resetSampleStudioPublish, type ChatAppsStatus, type StudioPublishInfo } from '@/api/studioPublish'
import { resetSampleAgents, sampleAgentsBackend } from '@/api/sampleBackend/agents'
import { resetSampleDeploy, sampleDeployBackend, seedSampleDeployment } from '@/api/sampleBackend/deploy'
import { setHostKindForTests, webHost } from '@/host'
import { agentRoutePatterns, routePaths, sampleAgentId } from '@/routes'
import { PutOnlinePage } from '@/pages/PutOnlinePage'
import { AgentOnlinePanel } from '@/pages/deploy/AgentOnlinePanel'
import { curlExampleOf, DoneStep, exampleInputsOf, runsEndpointOf } from './StudioPublishPage'

const publishInfo: StudioPublishInfo = {
  team: 'insignia',
  provider: 'aws',
  region: 'ap-southeast-1',
  deploymentName: 'insignia-maps-leads',
  functionName: 'graphrt-insignia-maps-leads',
  apiAddress: null,
  roleConfigured: true,
  runsKept: 30,
  maxRequestSeconds: 900,
  canPublish: true,
  schedulesAvailable: true,
  alwaysOn: { available: false, canConnect: false, fly: { connected: false, org: null }, googleCloud: { connected: false, summary: null } },
}

const alwaysOnOffered = { available: true, canConnect: true, fly: { connected: true, org: null }, googleCloud: { connected: false, summary: null } }

interface ServerOptions {
  info?: Partial<StudioPublishInfo>
  deployment?: DeploymentView | null
  chatApps?: ChatAppsStatus
}

/**
 * Graphrt Studio in tests: the web host, with the builder server's commands answered from the
 * sample backend (so the wizard sees the same answers the desktop sample gives).
 */
function useStudioServer({ info = {}, deployment = null, chatApps = { telegram: false, slack: false } }: ServerOptions = {}) {
  setHostKindForTests('web')
  const deployCalls: Array<{ agentId: string; options: DeployOptions }> = []
  const connectCalls: Array<{ accessToken: string; org: string | null }> = []
  const googleKeys: string[] = []
  const savedApps: ChatAppsStatus = { ...chatApps }
  const invoke = vi.spyOn(webHost, 'invoke').mockImplementation(async (command, commandArguments = {}) => {
    const agentId = String(commandArguments.agentId ?? sampleAgentId)
    switch (command) {
      case 'studio_publish_info':
        return { ...publishInfo, ...info }
      case 'get_agent':
        return { ...(await sampleAgentsBackend.getAgent(agentId)), kind: 'chatbot' }
      case 'connect_fly_account':
        connectCalls.push({ accessToken: String(commandArguments.accessToken), org: (commandArguments.org as string | null) ?? null })
        info.alwaysOn = { ...alwaysOnOffered, ...info.alwaysOn, fly: { connected: true, org: null } }
        return null
      case 'connect_google_service_account':
        googleKeys.push(String(commandArguments.keyFile))
        info.alwaysOn = { ...alwaysOnOffered, ...info.alwaysOn, googleCloud: { connected: true, summary: 'Service account graphrt@acme.iam.gserviceaccount.com' } }
        return null
      case 'list_google_cloud_projects':
        return [{ id: 'acme-agents', name: 'Acme agents', billing: 'enabled' }]
      case 'get_online_chat_apps':
        return savedApps
      case 'save_online_chat_apps': {
        const input = commandArguments.input as { telegramToken?: string; slackBotToken?: string; slackAppToken?: string }
        if (input.telegramToken) savedApps.telegram = true
        if (input.slackBotToken && input.slackAppToken) savedApps.slack = true
        return savedApps
      }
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
        const options = commandArguments.options as DeployOptions
        seedSampleDeployment(agentId, options.provider === 'fly' ? { provider: 'fly', url: 'https://insignia-maps-leads.fly.dev/', region: 'sin' } : { provider: 'aws', url: 'https://abc123.lambda-url.ap-southeast-1.on.aws/', region: 'ap-southeast-1' }, false, undefined, options.environment ?? 'prod')
        const view = await sampleDeployBackend.getAgentDeployment(agentId, options.environment)
        return { view, apiKey: 'grk_once_1234', workflow: 'agent', memoryKept: null, memoryUnconfirmed: false, telegramWebhookError: null }
      }
      default:
        throw { code: 'not_found', message: `No ${command} in this test` }
    }
  })
  vi.spyOn(webHost, 'listen').mockResolvedValue(() => {})
  return { invoke, deployCalls, connectCalls, googleKeys }
}

function renderWizard(path: string = routePaths.putOnline) {
  return render(
    <MemoryRouter initialEntries={[path]}>
      <Routes>
        <Route path={agentRoutePatterns.putOnline} element={<PutOnlinePage />} />
        <Route path={agentRoutePatterns.ownServer} element={<p>My own server page</p>} />
      </Routes>
    </MemoryRouter>,
  )
}

beforeEach(() => {
  resetSampleAgents()
  resetSampleDeploy()
  resetSampleStudioPublish()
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

    await userEvent.click(within(access).getByRole('button', { name: 'Publish to dev' }))
    expect(await screen.findByRole('heading', { name: 'Maps leads to WhatsApp is in dev' })).toBeInTheDocument()
    expect(deployCalls).toEqual([{ agentId: sampleAgentId, options: expect.objectContaining({ provider: 'aws', mode: 'scale_to_zero', region: 'ap-southeast-1', environment: 'dev' }) }])
    expect(screen.getByText('https://abc123.lambda-url.ap-southeast-1.on.aws/v1/workflows/agent/runs')).toBeInTheDocument()
    expect(screen.getByText('grk_once_1234')).toBeInTheDocument()
    expect(screen.getByText(/Authorization: Bearer grk_once_1234/)).toBeInTheDocument()
    expect(screen.getByRole('link', { name: 'Open Runs' })).toHaveAttribute('href', `${routePaths.runs}?where=online`)
  })

  it('keeps the Function URL for dev, whatever tidy address the server names', async () => {
    useStudioServer({ info: { apiAddress: 'https://insignia.studio.graphrt.com/api/maps-leads' } })
    renderWizard()
    await userEvent.click(await screen.findByRole('button', { name: 'Continue' }))
    await userEvent.click(within(screen.getByRole('region', { name: 'Name and access' })).getByRole('button', { name: 'Publish to dev' }))
    expect(await screen.findByRole('heading', { name: 'Maps leads to WhatsApp is in dev' })).toBeInTheDocument()
    expect(screen.getByText('https://abc123.lambda-url.ap-southeast-1.on.aws/v1/workflows/agent/runs')).toBeInTheDocument()
    expect(screen.queryByText(/studio\.graphrt\.com\/api\//)).not.toBeInTheDocument()
  })

  it('lets the owner add the Telegram bot token on the Publish page and publishes with Telegram on', async () => {
    const { deployCalls, invoke } = useStudioServer()
    renderWizard(`${routePaths.putOnline}?screen=review`)
    const channels = await screen.findByRole('region', { name: 'Answer in chat apps' })
    // The token is typed by the person and never shown again.
    const token = await within(channels).findByLabelText(/Telegram bot token/)
    expect(token).toHaveAttribute('type', 'password')
    await userEvent.type(token, '123456:fakebottokenfakebottoken_1')
    await userEvent.click(within(channels).getByRole('button', { name: 'Save' }))
    const checkbox = await within(channels).findByRole('checkbox', { name: 'Answer on Telegram' })
    expect(checkbox).toBeChecked()
    expect(within(channels).queryByDisplayValue('123456:fakebottokenfakebottoken_1')).not.toBeInTheDocument()
    expect(invoke).toHaveBeenCalledWith('save_online_chat_apps', { agentId: sampleAgentId, input: { telegramToken: '123456:fakebottokenfakebottoken_1' } })

    await userEvent.click(screen.getByRole('button', { name: 'Publish to dev' }))
    expect(await screen.findByRole('heading', { name: 'Maps leads to WhatsApp is in dev' })).toBeInTheDocument()
    expect(deployCalls).toEqual([{ agentId: sampleAgentId, options: expect.objectContaining({ provider: 'aws', features: expect.objectContaining({ telegram: true }) }) }])
  })

  it('keeps the times the person added for the promotion to prod, and can remove them', async () => {
    const { deployCalls } = useStudioServer()
    renderWizard(`${routePaths.putOnline}?screen=review`)
    const schedules = await screen.findByRole('region', { name: 'Runs by itself' })
    expect(within(schedules).getByText('No times yet.')).toBeInTheDocument()

    await userEvent.click(within(schedules).getByRole('button', { name: 'Add a time' }))
    await userEvent.click(within(schedules).getByRole('button', { name: 'Add' }))
    expect(within(schedules).getByText('Weekdays at 09:00')).toBeInTheDocument()
    expect(within(schedules).getByText('Asia/Jakarta (WIB)')).toBeInTheDocument()
    expect(within(schedules).getByText('The times run in prod. They start when you promote to prod.')).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Publish to dev' }))
    await screen.findByRole('heading', { name: 'Maps leads to WhatsApp is in dev' })
    expect(deployCalls[0]?.options?.features?.schedules).toEqual([{ name: 'weekdays-0900', cron: '0 0 9 * * Mon-Fri', timezone: 'Asia/Jakarta', inputs: expect.any(Object) }])
  })

  it('removes a time before publishing', async () => {
    const { deployCalls } = useStudioServer()
    renderWizard(`${routePaths.putOnline}?screen=review`)
    const schedules = await screen.findByRole('region', { name: 'Runs by itself' })
    await userEvent.click(within(schedules).getByRole('button', { name: 'Add a time' }))
    await userEvent.click(within(schedules).getByRole('button', { name: 'Add' }))
    await userEvent.click(within(schedules).getByRole('button', { name: 'Remove Weekdays at 09:00' }))
    expect(within(schedules).getByText('No times yet.')).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Publish to dev' }))
    await screen.findByRole('heading', { name: 'Maps leads to WhatsApp is in dev' })
    expect(deployCalls[0]?.options?.features?.schedules).toEqual([])
  })

  it('says running by itself is not set up when the server has no role for it', async () => {
    useStudioServer({ info: { schedulesAvailable: false } })
    renderWizard(`${routePaths.putOnline}?screen=review`)
    const schedules = await screen.findByRole('region', { name: 'Runs by itself' })
    expect(within(schedules).getByText('Running by itself is not set up on this Studio yet. Ask the owner of the team.')).toBeInTheDocument()
    expect(within(schedules).queryByRole('button', { name: 'Add a time' })).not.toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Publish to dev' })).toBeEnabled()
  })

  it('hides Publish from someone who may not publish and says who can', async () => {
    useStudioServer({ info: { canPublish: false } })
    renderWizard(`${routePaths.putOnline}?screen=review`)
    expect(await screen.findByText('Only the owner or an operator of the team can publish. Ask them to publish this agent.')).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Publish to dev' })).not.toBeInTheDocument()
  })

  it('keeps Publish off while the server has no AWS role for the team', async () => {
    useStudioServer({ info: { roleConfigured: false } })
    renderWizard(`${routePaths.putOnline}?screen=review`)
    expect(await screen.findByText('Publishing is not set up on this Studio yet. Ask the owner of the team.')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Publish to dev' })).toBeDisabled()
  })

  it('says the update of a published API and keeps its key', async () => {
    seedSampleDeployment(sampleAgentId, { provider: 'aws', region: 'ap-southeast-1' })
    const deployment = await sampleDeployBackend.getAgentDeployment(sampleAgentId)
    useStudioServer({ deployment })
    renderWizard(`${routePaths.putOnline}?screen=review`)
    expect(await screen.findByRole('heading', { name: 'Update the API' })).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Publish the changes to dev' })).toBeEnabled()
  })
})

describe('Publish as API: the second place, always on', () => {
  it('offers the place only when the server can put agents there, and says plainly when to use which', async () => {
    useStudioServer({ info: { alwaysOn: alwaysOnOffered } })
    renderWizard()
    await screen.findByRole('heading', { name: 'Ready to publish' })
    expect(screen.getByRole('list', { name: 'Steps' })).toHaveTextContent(/Check.*Where.*Name and access.*Done/)
    await userEvent.click(screen.getByRole('button', { name: 'Continue' }))
    const place = screen.getByRole('region', { name: 'Where should it run?' })
    expect(within(place).getByText('Answers when called')).toBeInTheDocument()
    expect(within(place).getByText(/cannot chat on Telegram or Slack/)).toBeInTheDocument()
    expect(within(place).getByText(/answering on Telegram or Slack|answer.*Telegram or Slack/i)).toBeInTheDocument()
    // The first place stays the choice that was there before.
    expect(within(place).getByRole('radio', { name: /Answers when called/ })).toBeChecked()
  })

  it('publishes always on to Fly.io in Asia, keeping the copy running', async () => {
    const { deployCalls } = useStudioServer({ info: { alwaysOn: alwaysOnOffered } })
    renderWizard()
    await screen.findByRole('heading', { name: 'Ready to publish' })
    await userEvent.click(screen.getByRole('button', { name: 'Continue' }))
    await userEvent.click(screen.getByRole('radio', { name: /Always on/ }))
    expect(screen.getByText('Fly.io is connected.')).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Continue' }))
    const access = screen.getByRole('region', { name: 'Name and access' })
    expect(within(access).getByText(/own Fly.io account, in Singapore. It keeps running/)).toBeInTheDocument()
    expect(within(access).getByText('No time limit for one call, so long jobs can finish.')).toBeInTheDocument()
    expect(within(access).queryByText(/up to 15 minutes/)).not.toBeInTheDocument()
    await userEvent.click(within(access).getByRole('button', { name: 'Publish' }))
    expect(await screen.findByRole('heading', { name: 'Maps leads to WhatsApp is published' })).toBeInTheDocument()
    expect(deployCalls).toEqual([{ agentId: sampleAgentId, options: expect.objectContaining({ provider: 'fly', mode: 'always_on', area: 'asia', region: null }) }])
    expect(screen.getByText('https://insignia-maps-leads.fly.dev/v1/workflows/agent/runs')).toBeInTheDocument()
  })

  it('lets the team save money: sleep when idle', async () => {
    const { deployCalls } = useStudioServer({ info: { alwaysOn: alwaysOnOffered } })
    renderWizard()
    await screen.findByRole('heading', { name: 'Ready to publish' })
    await userEvent.click(screen.getByRole('button', { name: 'Continue' }))
    await userEvent.click(screen.getByRole('radio', { name: /Always on/ }))
    await userEvent.click(screen.getByRole('radio', { name: /Sleep when nobody uses it/ }))
    await userEvent.click(screen.getByRole('button', { name: 'Continue' }))
    expect(screen.getByText(/It sleeps when nobody uses it and wakes on the next call/)).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Publish' }))
    await screen.findByRole('heading', { name: 'Maps leads to WhatsApp is published' })
    expect(deployCalls[0]?.options).toEqual(expect.objectContaining({ provider: 'fly', mode: 'scale_to_zero' }))
  })

  it('takes Telegram and Slack tokens, keeps the copy running and turns both channels on', async () => {
    const { deployCalls } = useStudioServer({ info: { alwaysOn: alwaysOnOffered } })
    renderWizard()
    await screen.findByRole('heading', { name: 'Ready to publish' })
    await userEvent.click(screen.getByRole('button', { name: 'Continue' }))
    await userEvent.click(screen.getByRole('radio', { name: /Always on/ }))
    await userEvent.click(screen.getByRole('radio', { name: /Sleep when nobody uses it/ }))
    await userEvent.type(screen.getByLabelText(/Telegram bot token/), '123456:fakebottokenfakebottoken_1')
    await userEvent.click(screen.getAllByRole('button', { name: 'Save' })[0])
    expect(await screen.findByText('Telegram is set up.')).toBeInTheDocument()
    await userEvent.type(screen.getByLabelText(/Slack bot token/), 'xoxb-1111-2222-fakebottoken')
    await userEvent.type(screen.getByLabelText(/Slack app token/), 'xapp-1-A111-2222-fakeapptoken')
    await userEvent.click(screen.getByRole('button', { name: 'Save' }))
    expect(await screen.findByText('Slack is set up.')).toBeInTheDocument()
    // A chat app needs a copy that keeps running: sleeping is no longer offered.
    expect(screen.getByRole('radio', { name: /Sleep when nobody uses it/ })).toBeDisabled()
    await userEvent.click(screen.getByRole('button', { name: 'Continue' }))
    expect(screen.getByText('Answers on Telegram, Slack too.')).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Publish' }))
    await screen.findByRole('heading', { name: 'Maps leads to WhatsApp is published' })
    expect(deployCalls[0]?.options).toEqual(expect.objectContaining({ provider: 'fly', mode: 'always_on', features: expect.objectContaining({ telegram: true, slack: true }) }))
  })

  it('lets the owner connect Fly.io first, then goes on', async () => {
    const { connectCalls } = useStudioServer({ info: { alwaysOn: { ...alwaysOnOffered, fly: { connected: false, org: null } } } })
    renderWizard()
    await screen.findByRole('heading', { name: 'Ready to publish' })
    await userEvent.click(screen.getByRole('button', { name: 'Continue' }))
    await userEvent.click(screen.getByRole('radio', { name: /Always on/ }))
    expect(screen.getByRole('button', { name: 'Continue' })).toBeDisabled()
    expect(screen.getByText('Connect Fly.io first, on the step before.')).toBeInTheDocument()
    await userEvent.type(screen.getByLabelText('Fly.io access key'), 'FlyV1 fm2_exampleexampleexampleexample')
    await userEvent.type(screen.getByLabelText(/Organization/), 'acme-team')
    await userEvent.click(screen.getByRole('button', { name: 'Connect Fly.io' }))
    expect(await screen.findByText('Fly.io is connected.')).toBeInTheDocument()
    expect(connectCalls).toEqual([{ accessToken: 'FlyV1 fm2_exampleexampleexampleexample', org: 'acme-team' }])
    expect(screen.getByRole('button', { name: 'Continue' })).toBeEnabled()
  })

  it('lets the owner connect Google Cloud with a service account key, pick a project, and publishes to Cloud Run', async () => {
    const { deployCalls, googleKeys } = useStudioServer({ info: { alwaysOn: alwaysOnOffered } })
    renderWizard()
    await screen.findByRole('heading', { name: 'Ready to publish' })
    await userEvent.click(screen.getByRole('button', { name: 'Continue' }))
    await userEvent.click(screen.getByRole('radio', { name: /^Always on/ }))
    await userEvent.click(screen.getByRole('radio', { name: /Google Cloud/ }))
    expect(screen.getByRole('button', { name: 'Continue' })).toBeDisabled()
    expect(screen.getByText('Connect Google Cloud and pick a project first, on the step before.')).toBeInTheDocument()
    fireEvent.change(screen.getByLabelText('Service account key (JSON)'), { target: { value: '{"type":"service_account"}' } })
    await userEvent.click(screen.getByRole('button', { name: 'Connect Google Cloud' }))
    expect(await screen.findByText(/Google Cloud is connected \(Service account graphrt@acme/)).toBeInTheDocument()
    expect(googleKeys).toEqual(['{"type":"service_account"}'])
    await waitFor(() => expect(screen.getByRole('button', { name: 'Continue' })).toBeEnabled())
    await userEvent.click(screen.getByRole('button', { name: 'Continue' }))
    const access = screen.getByRole('region', { name: 'Name and access' })
    expect(within(access).getByText(/own Google Cloud project, in/)).toBeInTheDocument()
    await userEvent.click(within(access).getByRole('button', { name: 'Publish' }))
    await screen.findByRole('heading', { name: 'Maps leads to WhatsApp is published' })
    expect(deployCalls[0]?.options).toEqual(expect.objectContaining({ provider: 'google_cloud', mode: 'always_on', cloudPlace: expect.objectContaining({ project: 'acme-agents' }) }))
  })

  it('sends a team with its own machine to the page that gives the file and the command', async () => {
    const { deployCalls } = useStudioServer({ info: { alwaysOn: alwaysOnOffered } })
    renderWizard()
    await screen.findByRole('heading', { name: 'Ready to publish' })
    await userEvent.click(screen.getByRole('button', { name: 'Continue' }))
    await userEvent.click(screen.getByRole('radio', { name: /^Always on/ }))
    await userEvent.click(screen.getByRole('radio', { name: /A computer or server of our own/ }))
    // Nothing of ours to connect or pay for, and no chat app fields: the client runs it.
    expect(screen.queryByText('Chat apps')).not.toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Show me how' }))
    expect(await screen.findByText('My own server page')).toBeInTheDocument()
    expect(deployCalls).toEqual([])
  })

  it('tells an operator to ask the owner, and never shows them the key form', async () => {
    useStudioServer({ info: { alwaysOn: { ...alwaysOnOffered, canConnect: false, fly: { connected: false, org: null } } } })
    renderWizard()
    await screen.findByRole('heading', { name: 'Ready to publish' })
    await userEvent.click(screen.getByRole('button', { name: 'Continue' }))
    await userEvent.click(screen.getByRole('radio', { name: /Always on/ }))
    expect(screen.getByText(/Ask the owner of the team to connect it/)).toBeInTheDocument()
    expect(screen.queryByLabelText('Fly.io access key')).not.toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Continue' })).toBeDisabled()
  })

  it('keeps an agent that is online on Fly.io on Fly.io when it is updated', async () => {
    seedSampleDeployment(sampleAgentId, { provider: 'fly', region: 'sin' })
    const deployment = await sampleDeployBackend.getAgentDeployment(sampleAgentId)
    const { deployCalls } = useStudioServer({ deployment, info: { alwaysOn: alwaysOnOffered } })
    renderWizard(`${routePaths.putOnline}?screen=review`)
    expect(await screen.findByRole('heading', { name: 'Update the API' })).toBeInTheDocument()
    expect(screen.getByRole('list', { name: 'Steps' })).not.toHaveTextContent('Where')
    await userEvent.click(screen.getByRole('button', { name: 'Publish the changes' }))
    await screen.findByRole('heading', { name: 'Maps leads to WhatsApp is published' })
    expect(deployCalls[0]?.options.provider).toBe('fly')
  })
})

describe('The agent file of an own server in Studio', () => {
  it('is written in the session download folder and then saved by the browser, with no save dialog', async () => {
    setHostKindForTests('web')
    vi.spyOn(webHost, 'invoke').mockImplementation(async (command) => {
      if (command === 'export_agent_file') return 'downloads/maps-leads.grt'
      throw { code: 'not_found', message: `No ${command} in this test` }
    })
    const download = vi.spyOn(webHost.files, 'download').mockResolvedValue(undefined)
    expect(await pickAgentFileSavePath('maps-leads')).toBe('downloads/maps-leads.grt')
    expect(await exportAgentFile(sampleAgentId, 'downloads/maps-leads.grt')).toBe('downloads/maps-leads.grt')
    expect(download).toHaveBeenCalledWith('downloads/maps-leads.grt')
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
    expect(parseStudioPublishInfo({ ...publishInfo, alwaysOn: { available: true, canConnect: false, fly: { connected: true, org: 'acme-team', secret: 'x' }, googleCloud: { connected: true, summary: 'Service account graphrt@acme.iam.gserviceaccount.com' } } }).alwaysOn).toEqual({ available: true, canConnect: false, fly: { connected: true, org: 'acme-team' }, googleCloud: { connected: true, summary: 'Service account graphrt@acme.iam.gserviceaccount.com' } })
    // A server that does not know the second place offers none.
    expect(parseStudioPublishInfo({ team: 'insignia' }).alwaysOn).toEqual({ available: false, canConnect: false, fly: { connected: false, org: null }, googleCloud: { connected: false, summary: null } })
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
  it('goes in front of /v1/workflows/<workflow>/runs, the Function URL as before otherwise', () => {
    const outcome = { workflow: 'agent', view: { deployment: { url: 'https://abc123.lambda-url.ap-southeast-1.on.aws/' } } } as Parameters<typeof runsEndpointOf>[0]
    expect(runsEndpointOf(outcome, 'https://insignia.studio.graphrt.com/api/menu-bot')).toBe('https://insignia.studio.graphrt.com/api/menu-bot/v1/workflows/agent/runs')
    expect(runsEndpointOf(outcome)).toBe('https://abc123.lambda-url.ap-southeast-1.on.aws/v1/workflows/agent/runs')
  })

  it('is read from the server answer, and left out when the server names none', () => {
    const base = { team: 'insignia' }
    expect(parseStudioPublishInfo({ ...base, apiAddress: 'https://insignia.studio.graphrt.com/api/menu-bot' }).apiAddress).toBe('https://insignia.studio.graphrt.com/api/menu-bot')
    expect(parseStudioPublishInfo(base).apiAddress).toBeNull()
    expect(parseStudioPublishInfo({ ...base, apiAddress: 42 }).apiAddress).toBeNull()
  })
})

describe('the Done card of a prod publish', () => {
  const prodOutcome = (apiKey: string | null) =>
    ({
      workflow: 'agent',
      apiKey,
      view: { deployment: { url: 'https://abc123.lambda-url.ap-southeast-1.on.aws/', environment: 'prod', deploymentName: 'insignia-maps-leads' } },
    }) as unknown as Parameters<typeof DoneStep>[0]['outcome']

  it('shows the tidy address first and the Function URL as the direct address', () => {
    setHostKindForTests(webHost.kind)
    render(
      <MemoryRouter>
        <DoneStep agentId={sampleAgentId} agentName="Maps leads" apiAddress="https://insignia.studio.graphrt.com/api/maps-leads" outcome={prodOutcome('grk_x')} />
      </MemoryRouter>,
    )
    expect(screen.getByText('https://insignia.studio.graphrt.com/api/maps-leads/v1/workflows/agent/runs')).toBeInTheDocument()
    expect(screen.getByText('Direct address (also works)')).toBeInTheDocument()
    expect(screen.getByText('https://abc123.lambda-url.ap-southeast-1.on.aws/v1/workflows/agent/runs')).toBeInTheDocument()
    expect(screen.getByText(/curl -X POST https:\/\/insignia\.studio\.graphrt\.com\/api\/maps-leads\/v1\/workflows\/agent\/runs/)).toBeInTheDocument()
  })

  it('shows only the Function URL when the server names no tidy address', () => {
    setHostKindForTests(webHost.kind)
    render(
      <MemoryRouter>
        <DoneStep agentId={sampleAgentId} agentName="Maps leads" apiAddress={null} outcome={prodOutcome(null)} />
      </MemoryRouter>,
    )
    expect(screen.getByText('https://abc123.lambda-url.ap-southeast-1.on.aws/v1/workflows/agent/runs')).toBeInTheDocument()
    expect(screen.queryByText('Direct address (also works)')).not.toBeInTheDocument()
  })
})
