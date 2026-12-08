import { fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { MemoryRouter, Route, Routes, useLocation } from 'react-router-dom'
import { resetSampleAgents } from '@/api/sampleBackend/agents'
import { getAgentDeployment } from '@/api/deploy'
import { resetSampleDeploy, setSampleCliStatus, setSampleCompatibility, setSampleGoesWith, setSampleImageNeeds, setSampleToolsKnowCloudRun, setSampleToolsKnowOnlineFeatures } from '@/api/sampleBackend/deploy'
import { agentRoutePatterns, routePaths, sampleAgentId } from '@/routes'
import { PutOnlinePage } from '../PutOnlinePage'
import { pickOption, optionLabels } from '@/test/selectUtils'

function CurrentLocation() {
  const location = useLocation()
  return <output aria-label="Current location">{`${location.pathname}${location.search}`}</output>
}

function renderWizard(path: string = routePaths.putOnline) {
  return render(
    <MemoryRouter initialEntries={[path]}>
      <Routes>
        <Route path={agentRoutePatterns.putOnline} element={<PutOnlinePage />} />
        <Route path="*" element={<CurrentLocation />} />
      </Routes>
    </MemoryRouter>,
  )
}

beforeEach(() => {
  resetSampleAgents()
  resetSampleDeploy()
})

async function connectFlyInPopup() {
  await userEvent.click(screen.getByRole('button', { name: 'Connect Fly.io' }))
  const dialog = screen.getByRole('dialog', { name: 'Connect Fly.io' })
  await userEvent.type(within(dialog).getByLabelText('Paste your access key'), 'FlyV1 test_token_0123456789abcdefghij')
  await userEvent.click(within(dialog).getByRole('button', { name: 'Connect' }))
  await within(dialog).findByText('Connected.')
  await userEvent.click(within(dialog).getByRole('button', { name: 'Done' }))
}

describe('PutOnlinePage', () => {
  it('walks Where → checklist → Provider → Review → progress → done, showing the key once', async () => {
    setSampleCompatibility(sampleAgentId, {
      ready: false,
      items: [
        {
          id: 'model:claude-code-cli',
          level: 'blocker',
          title: 'Claude Code only works on this computer — use OpenAI instead',
          detail: 'Online, it needs an AI service you have connected.',
          fix: { kind: 'switch_model', fromProvider: 'claude-code-cli', toProvider: 'openai', toProviderName: 'OpenAI' },
          fixLabel: 'Use OpenAI (already connected)',
        },
      ],
    })
    renderWizard()
    const stepper = screen.getByRole('list', { name: 'Steps' })
    expect(within(stepper).getAllByRole('listitem')).toHaveLength(3)
    expect(screen.getByRole('radio', { name: /Online/ })).toBeChecked()
    expect(screen.getByText('Nothing goes online until you review and confirm')).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Next' }))

    expect(await screen.findByText('1 thing to change before this agent can run online')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Continue' })).toBeDisabled()
    await userEvent.click(screen.getByRole('button', { name: 'Use OpenAI (already connected)' }))
    expect(await screen.findByText('Ready to go online')).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Continue' }))

    expect(screen.getByRole('heading', { name: 'Where online?' })).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Next' })).toBeDisabled()
    await connectFlyInPopup()
    await userEvent.click(screen.getByRole('button', { name: 'Next' }))

    expect(await screen.findByRole('heading', { name: 'Review' })).toBeInTheDocument()
    expect(screen.getByText('Your OpenAI key')).toBeInTheDocument()
    expect(screen.getByText(/Online deploy needs the graphrt tools \(download ~9 MB\)/)).toBeInTheDocument()
    const putOnline = screen.getByRole('button', { name: 'Put it online' })
    expect(putOnline).toBeDisabled()
    await userEvent.click(screen.getByRole('button', { name: 'Allow download' }))
    await screen.findByText('Saves money')
    await pickOption(userEvent.setup(), screen.getByRole('combobox', { name: 'Server location' }), 'asia')
    await userEvent.click(screen.getByRole('checkbox', { name: 'I understand Fly.io bills me for this' }))
    await screen.findByRole('button', { name: 'Put it online' })
    expect(screen.getByRole('button', { name: 'Put it online' })).toBeEnabled()
    await userEvent.click(screen.getByRole('button', { name: 'Put it online' }))

    expect(await screen.findByRole('heading', { level: 2, name: /is online$/ })).toBeInTheDocument()
    expect(screen.getByText('grk_••••••••••••••••')).toBeInTheDocument()
    await userEvent.click(screen.getByText('Connection details for developers'))
    expect(screen.getByText(/\/v1\/workflows\/agent\/runs$/)).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Show access key once' }))
    expect(screen.getByText('grk_sample_preview_key')).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Show access key once' })).not.toBeInTheDocument()

    await userEvent.click(screen.getByRole('button', { name: 'Make a new key' }))
    expect(screen.getByText(/The current one stops working/)).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Make a new key' }))
    expect(await screen.findByText('grk_sample_new_key_1')).toBeInTheDocument()
    expect(screen.getByText(/Shown once. The old key no longer works/)).toBeInTheDocument()
  })

  it('passes an Advanced server image and refuses one that is not an image name', async () => {
    renderWizard()
    await userEvent.click(screen.getByRole('button', { name: 'Next' }))
    await userEvent.click(await screen.findByRole('button', { name: 'Continue' }))
    await connectFlyInPopup()
    await userEvent.click(screen.getByRole('button', { name: 'Next' }))
    await screen.findByRole('heading', { name: 'Review' })
    await userEvent.click(screen.getByRole('button', { name: 'Allow download' }))
    await screen.findByRole('button', { name: 'Put it online' })
    expect(screen.getByLabelText('Server image')).toHaveValue('')
    await userEvent.type(screen.getByLabelText('Server image'), 'not an image')
    await userEvent.click(screen.getByRole('checkbox', { name: /bills me/ }))
    await userEvent.click(screen.getByRole('button', { name: 'Put it online' }))
    expect(await screen.findByRole('alert')).toHaveTextContent('is not an image name')
  })

  async function openReview() {
    renderWizard()
    await userEvent.click(screen.getByRole('button', { name: 'Next' }))
    await userEvent.click(await screen.findByRole('button', { name: 'Continue' }))
    await connectFlyInPopup()
    await userEvent.click(screen.getByRole('button', { name: 'Next' }))
    await screen.findByRole('heading', { name: 'Review' })
  }

  it('says which helpers, spending limit and memory go online with the agent', async () => {
    setSampleGoesWith(sampleAgentId, { helpers: ['Stock checker'], spending: { maxCostMicros: 50_000, maxTotalTokens: null }, moneyLimitStays: false, limitStaysHere: false, remembers: true, memoryKept: true })
    await openReview()
    const section = screen.getByRole('region', { name: 'Goes online with it' })
    expect(within(section).getByText('Stock checker')).toBeInTheDocument()
    expect(within(section).getByText('Up to $0.05 per run')).toBeInTheDocument()
    expect(within(section).getByText('What it remembers about customers')).toBeInTheDocument()
  })

  it('warns on the Review and does not put it online when the provider cannot keep what the agent remembers', async () => {
    setSampleGoesWith(sampleAgentId, { helpers: [], spending: null, moneyLimitStays: false, limitStaysHere: false, remembers: true, memoryKept: false })
    await openReview()
    expect(screen.getByRole('note')).toHaveTextContent("Fly.io can't keep what it remembers")
    expect(screen.getByRole('button', { name: 'Put it online' })).toBeDisabled()
  })

  it('says when the money limit stays on this computer and only the token limit goes', async () => {
    setSampleGoesWith(sampleAgentId, { helpers: [], spending: { maxCostMicros: null, maxTotalTokens: 20_000 }, moneyLimitStays: true, limitStaysHere: false, remembers: false, memoryKept: null })
    await openReview()
    const section = screen.getByRole('region', { name: 'Goes online with it' })
    expect(within(section).getByText('Up to 20,000 tokens per run. Online, runs stop at the token limit: the money limit applies on this computer only.')).toBeInTheDocument()
  })

  it('does not put it online on a server image too old for its helpers, and says why', async () => {
    setSampleCliStatus({ status: 'installed', version: '0.6.5', downloadSizeBytes: null, onlineFeatures: true })
    setSampleImageNeeds(sampleAgentId, { features: ['helpers', 'spending_limit'], version: '0.6.5' }, 'ghcr.io/graphrt/graphrt:0.6.4')
    await openReview()
    expect(screen.getByText(/runs graphrt 0.6.4, which is too old for its helper agents and its spending limit/)).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Put it online' })).toBeDisabled()
  })

  it('warns before putting it online on a server image whose graphrt version cannot be told', async () => {
    setSampleCliStatus({ status: 'installed', version: '0.6.5', downloadSizeBytes: null, onlineFeatures: true })
    setSampleImageNeeds(sampleAgentId, { features: ['memory'], version: '0.6.5' }, 'registry.fly.io/shop:e2e188')
    await openReview()
    expect(screen.getByRole('note')).toHaveTextContent("The app can't tell whether the server image you chose supports its memory")
  })

  it('says when none of the spending limit goes, so online runs have no limit', async () => {
    setSampleGoesWith(sampleAgentId, { helpers: [], spending: null, moneyLimitStays: false, limitStaysHere: true, remembers: false, memoryKept: null })
    await openReview()
    const section = screen.getByRole('region', { name: 'Goes online with it' })
    expect(within(section).getByText(/online runs have no limit/)).toBeInTheDocument()
  })

  it('reads the Review again once the tools are downloaded', async () => {
    setSampleCliStatus({ status: 'not_installed', version: '0.9.0', downloadSizeBytes: 9_400_000, onlineFeatures: false })
    await openReview()
    expect(screen.queryByRole('note')).not.toBeInTheDocument()
    // What the downloaded tools say: this place cannot keep what it remembers.
    setSampleGoesWith(sampleAgentId, { helpers: [], spending: null, moneyLimitStays: false, limitStaysHere: false, remembers: true, memoryKept: false })
    await userEvent.click(screen.getByRole('button', { name: 'Allow download' }))
    expect(await screen.findByRole('note')).toHaveTextContent("Fly.io can't keep what it remembers")
    expect(screen.getByRole('button', { name: 'Put it online' })).toBeDisabled()
    expect(screen.getByText(/It can't go online here while it remembers customers/)).toBeInTheDocument()
  })

  it('does not promise memory online when the tools do not say where it is kept', async () => {
    setSampleGoesWith(sampleAgentId, { helpers: [], spending: null, moneyLimitStays: false, limitStaysHere: false, remembers: true, memoryKept: null })
    await openReview()
    const section = screen.getByRole('region', { name: 'Goes online with it' })
    expect(within(section).getByText(/Whether this place keeps what it remembers online is not known yet/)).toBeInTheDocument()
    expect(within(section).queryByText(/The online copy keeps its own memory/)).not.toBeInTheDocument()
  })

  it('puts the chat page and the phone page online with the agent, once the tools are there', async () => {
    await openReview()
    // Before the tools are downloaded nothing can be chosen, and the page says what to do.
    expect(screen.getByText('Download the graphrt tools first to choose these.')).toBeInTheDocument()
    expect(screen.getByRole('checkbox', { name: /Chat page/ })).toBeDisabled()
    await userEvent.click(screen.getByRole('button', { name: 'Allow download' }))
    await screen.findByRole('button', { name: 'Put it online' })

    await userEvent.click(screen.getByRole('checkbox', { name: /Chat page/ }))
    await userEvent.type(screen.getByLabelText(/Your website/), 'www.toko-kue.example/menu')
    await userEvent.click(screen.getByRole('checkbox', { name: /Follow it from your phone/ }))
    await userEvent.click(screen.getByRole('checkbox', { name: /bills me/ }))
    await userEvent.click(screen.getByRole('button', { name: 'Put it online' }))
    await screen.findByRole('heading', { name: /is online/ }, { timeout: 5000 })

    const view = await getAgentDeployment(sampleAgentId)
    expect(view?.features).toMatchObject({ chat: true, chatAudience: 'guests', embedSite: 'https://www.toko-kue.example', phone: true, notifications: false })
  })

  it('says honestly that the chat page and the phone page need an app update when the tools are too old', async () => {
    setSampleToolsKnowOnlineFeatures(false)
    await openReview()
    await userEvent.click(screen.getByRole('button', { name: 'Allow download' }))
    await screen.findByRole('button', { name: 'Put it online' })
    expect(screen.getByText(/need newer graphrt tools than this version of the app can download\. They come with an app update\./)).toBeInTheDocument()
    expect(screen.getByRole('checkbox', { name: /Chat page/ })).toBeDisabled()
    // The agent itself still goes online.
    await userEvent.click(screen.getByRole('checkbox', { name: /bills me/ }))
    expect(screen.getByRole('button', { name: 'Put it online' })).toBeEnabled()
  })

  it('says online deploy is not available yet when no graphrt release is pinned', async () => {
    setSampleCliStatus({ status: 'not_available', version: null, downloadSizeBytes: null, onlineFeatures: false })
    renderWizard()
    await userEvent.click(screen.getByRole('button', { name: 'Next' }))
    await userEvent.click(await screen.findByRole('button', { name: 'Continue' }))
    await connectFlyInPopup()
    await userEvent.click(screen.getByRole('button', { name: 'Next' }))
    expect(await screen.findByText(/Online deploy is not available yet\. It needs a graphrt release that can put agents online/)).toBeInTheDocument()
    expect(screen.getByText(/matching graphrt server image/)).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Allow download' })).not.toBeInTheDocument()
    await userEvent.click(screen.getByRole('checkbox', { name: /bills me/ }))
    expect(screen.getByRole('button', { name: 'Put it online' })).toBeDisabled()
  })

  it('labels other providers as coming soon after they connect', async () => {
    renderWizard()
    await userEvent.click(screen.getByRole('button', { name: 'Next' }))
    await userEvent.click(await screen.findByRole('button', { name: 'Continue' }))
    await userEvent.click(screen.getByText('Other providers — for teams that already use them'))
    expect(screen.getAllByText('Coming soon')).toHaveLength(2)
    await userEvent.click(screen.getByRole('button', { name: 'Connect Microsoft Azure' }))
    const dialog = screen.getByRole('dialog', { name: 'Connect Microsoft Azure' })
    fireEvent.change(within(dialog).getByLabelText('Tenant ID'), { target: { value: '72f988bf-86f1-41af-91ab-2d7cd011db47' } })
    fireEvent.change(within(dialog).getByLabelText('App (client) ID'), { target: { value: '11111111-2222-3333-4444-555555555555' } })
    await userEvent.click(within(dialog).getByRole('button', { name: /Paste a client secret instead/ }))
    fireEvent.change(within(dialog).getByLabelText('Client secret'), { target: { value: 's3cret~value' } })
    await userEvent.click(within(dialog).getByRole('button', { name: 'Connect' }))
    await userEvent.click(await within(dialog).findByRole('button', { name: 'Done' }))
    await userEvent.click(screen.getByRole('button', { name: 'Next' }))
    expect(await screen.findByText(/Putting agents online with Microsoft Azure is coming soon/)).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Coming soon' })).toBeDisabled()
  })

  it('puts an agent on Google Cloud: sign in, a project with billing, a region, then its address', async () => {
    renderWizard()
    await userEvent.click(screen.getByRole('button', { name: 'Next' }))
    await userEvent.click(await screen.findByRole('button', { name: 'Continue' }))
    // Next to Fly.io, not folded away with the providers that are coming soon.
    expect(screen.getByRole('radio', { name: 'Google Cloud' })).toBeVisible()
    await userEvent.click(screen.getByRole('button', { name: 'Connect Google Cloud' }))
    const dialog = screen.getByRole('dialog', { name: 'Sign in with Google' })
    await userEvent.click(within(dialog).getByRole('button', { name: 'Sign in with Google' }))
    await userEvent.click(await within(dialog).findByRole('button', { name: 'Done' }))
    expect(screen.getByRole('radio', { name: 'Google Cloud' })).toBeChecked()
    expect(screen.getByText('Signed in as ana@acme.com')).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Next' }))

    expect(await screen.findByRole('heading', { name: 'Review' })).toBeInTheDocument()
    expect(screen.getByText('Google Cloud project and region')).toBeInTheDocument()
    const project = await screen.findByLabelText('Project')
    await waitFor(async () => expect(await optionLabels(userEvent.setup(), project)).toContain('Acme agents (acme-agents)'))
    expect(project).toHaveAttribute('data-value', 'acme-agents')
    expect(screen.getByLabelText('Region')).toHaveAttribute('data-value', 'asia-southeast2')
    expect(screen.queryByRole('combobox', { name: 'Server location' })).not.toBeInTheDocument()

    await pickOption(userEvent.setup(), project, 'acme-sandbox-2')
    expect(screen.getByText(/needs a billing account on acme-sandbox-2/)).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Turn on billing' })).toBeInTheDocument()
    expect(screen.getByText('Pick a project with billing to continue')).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Allow download' }))
    await screen.findByText('Saves money')
    await userEvent.click(screen.getByRole('checkbox', { name: 'I understand Google Cloud bills me for this' }))
    expect(screen.getByRole('button', { name: 'Put it online' })).toBeDisabled()

    await pickOption(userEvent.setup(), project, 'acme-agents')
    await pickOption(userEvent.setup(), screen.getByLabelText('Region'), 'asia-southeast1')
    expect(screen.getByRole('button', { name: 'Put it online' })).toBeEnabled()
    await userEvent.click(screen.getByRole('button', { name: 'Put it online' }))
    expect(await screen.findByRole('heading', { level: 2, name: /is online$/ }, { timeout: 5000 })).toBeInTheDocument()
    const view = await getAgentDeployment(sampleAgentId)
    expect(view?.deployment.provider).toBe('google_cloud')
    expect(view?.deployment.url).toMatch(/\.a\.run\.app$/)
    expect(view?.place).toEqual({ project: 'acme-agents', region: 'asia-southeast1' })
  })

  it('keeps Google Cloud with the providers that are coming soon while the graphrt tools cannot use it', async () => {
    setSampleToolsKnowCloudRun(false)
    renderWizard()
    await userEvent.click(screen.getByRole('button', { name: 'Next' }))
    await userEvent.click(await screen.findByRole('button', { name: 'Continue' }))
    expect(screen.getByRole('radio', { name: 'Google Cloud' })).not.toBeVisible()
    await userEvent.click(screen.getByText('Other providers — for teams that already use them'))
    expect(screen.getAllByText('Coming soon')).toHaveLength(3)
  })

  it('puts an agent on AWS with a profile of this computer, a region and no store features', async () => {
    renderWizard()
    await userEvent.click(screen.getByRole('button', { name: 'Next' }))
    await userEvent.click(await screen.findByRole('button', { name: 'Continue' }))
    expect(screen.getByRole('radio', { name: 'AWS' })).toBeVisible()
    await userEvent.click(screen.getByRole('button', { name: 'Connect AWS' }))
    const dialog = screen.getByRole('dialog', { name: 'Connect AWS' })
    expect(within(dialog).getByText(/create a user for Graphrt/)).toBeInTheDocument()
    expect(within(dialog).getByLabelText('Graphrt deploy policy')).toHaveTextContent('arn:aws:lambda:*:*:function:graphrt-*')
    expect(await within(dialog).findByText(/signs in another way/)).toBeInTheDocument()
    await userEvent.click(within(dialog).getByRole('button', { name: 'Use default' }))
    expect(await within(dialog).findByText(/Profile default · account 123456789012/)).toBeInTheDocument()
    await userEvent.click(within(dialog).getByRole('button', { name: 'Done' }))
    expect(screen.getByRole('radio', { name: 'AWS' })).toBeChecked()
    await userEvent.click(screen.getByRole('button', { name: 'Next' }))

    expect(await screen.findByRole('heading', { name: 'Review' })).toBeInTheDocument()
    expect(screen.getByText('AWS region')).toBeInTheDocument()
    expect(screen.getByLabelText('Region')).toHaveAttribute('data-value', 'ap-southeast-3')
    expect(screen.queryByText('Always ready')).not.toBeInTheDocument()
    expect(screen.getByText(/nothing runs, or is billed/)).toBeInTheDocument()
    expect(screen.queryByText('Follow it from your phone')).not.toBeInTheDocument()
    expect(screen.getByText(/agents on AWS get with a later app update/)).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Allow download' }))
    await screen.findByText('Saves money')
    await pickOption(userEvent.setup(), screen.getByLabelText('Region'), 'ap-southeast-1')
    await userEvent.click(screen.getByRole('checkbox', { name: 'I understand AWS bills me for this' }))
    await userEvent.click(screen.getByRole('button', { name: 'Put it online' }))
    expect(await screen.findByRole('heading', { level: 2, name: /is online$/ }, { timeout: 5000 })).toBeInTheDocument()
    const view = await getAgentDeployment(sampleAgentId)
    expect(view?.deployment.provider).toBe('aws')
    expect(view?.deployment.region).toBe('ap-southeast-1')
    expect(view?.deployment.url).toMatch(/\.lambda-url\.ap-southeast-1\.on\.aws\/$/)
  })

  it('sends "This computer" back to the builder and "My own server" to its page', async () => {
    renderWizard()
    await userEvent.click(screen.getByText('For IT teams'))
    await userEvent.click(screen.getByRole('radio', { name: /My own server/ }))
    await userEvent.click(screen.getByRole('button', { name: 'Next' }))
    expect(screen.getByLabelText('Current location')).toHaveTextContent(`/agents/${sampleAgentId}/own-server`)
  })
})
