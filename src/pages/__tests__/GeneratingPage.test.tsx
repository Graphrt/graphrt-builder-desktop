import { act, fireEvent, render, screen, within } from '@testing-library/react'
import { MemoryRouter, Route, Routes, useLocation } from 'react-router-dom'
import { BackendError, toBackendError } from '@/api/client'
import { resetSampleAgents } from '@/api/sampleBackend/agents'
import { readStoredAgent } from '@/api/sampleBackend/sampleAgentStore'
import { resetSampleBuilder, sampleBuildDrafts, sampleBuilderBackend, sampleBuildTiming, sampleBuiltChatbotId } from '@/api/sampleBackend/builder'
import { setSampleDelayScale } from '@/api/sampleBackend/sampleResponse'
import { resetSampleCredentials, sampleCredentialsBackend } from '@/api/sampleBackend/credentials'
import { resetSamplePlugins, samplePluginsBackend, setSampleAgentPluginNeeds } from '@/api/sampleBackend/plugins'
import { isTestRunRequested } from '@/pages/agent-builder/testRunRequest'
import { openBuilderDelayMs } from '@/pages/agent-builder/useAgentBuild'
import { agentPath, connectionsTabPath, routePaths } from '@/routes'
import { GeneratingPage } from '../GeneratingPage'

const buildRequestState = { buildRequest: { description: 'Find cafes and message them', kind: 'task' } }

/** Stand-in for chatbot setup (14) that shows which chatbot it was asked to open. */
function ChatbotSetupStandIn() {
  const { search } = useLocation()
  return <p>Chatbot setup of {new URLSearchParams(search).get('agentId') ?? 'no agent'}</p>
}

/** Stand-in for the builder (04) that shows whether it was opened to run the test. */
function BuilderStandIn() {
  const { state } = useLocation()
  return <p>Builder screen{isTestRunRequested(state) ? ' with a test run' : ''}</p>
}

function renderGeneratingPage(locationState: unknown = buildRequestState) {
  return render(
    <MemoryRouter initialEntries={[{ pathname: routePaths.generating, state: locationState }]}>
      <Routes>
        <Route path={routePaths.generating} element={<GeneratingPage />} />
        <Route path={agentPath('builder', 'maps-leads')} element={<BuilderStandIn />} />
        <Route path={agentPath('builder', 'waiting-bot')} element={<BuilderStandIn />} />
        <Route path={routePaths.chatbotSetup} element={<ChatbotSetupStandIn />} />
        <Route path={connectionsTabPath('models')} element={<p>Connections screen</p>} />
        <Route path={routePaths.newAgent} element={<p>New agent screen</p>} />
      </Routes>
    </MemoryRouter>,
  )
}

/** Lets pending promises settle, then moves fake time forward. */
async function advanceBy(milliseconds: number) {
  await act(() => vi.advanceTimersByTimeAsync(milliseconds))
}

describe('GeneratingPage', () => {
  beforeEach(() => {
    vi.useFakeTimers()
    // These tests step through the build stages, so keep the real pauses
    setSampleDelayScale(1)
    resetSampleAgents()
    resetSampleBuilder()
    resetSampleCredentials()
    resetSamplePlugins()
  })
  afterEach(() => {
    vi.useRealTimers()
    vi.restoreAllMocks()
  })

  it('builds the request from the new agent screen with progress driving the checklist', async () => {
    const buildAgentSpy = vi.spyOn(sampleBuilderBackend, 'buildAgent')
    renderGeneratingPage()
    expect(screen.getByText('Find cafes and message them')).toBeInTheDocument()
    expect(screen.getByRole('heading', { name: 'New agent' })).toBeInTheDocument()
    await advanceBy(0)
    expect(buildAgentSpy).toHaveBeenCalledWith({ description: 'Find cafes and message them', kind: 'task' }, expect.any(Function))
    expect(screen.getByText('Building your agent')).toBeInTheDocument()
    expect(screen.getByText(/Understood the job/)).toHaveTextContent('In progress')

    await advanceBy(sampleBuildTiming.buildStageDelayMs * 2)
    expect(screen.getByText(/Understood the job/)).toHaveTextContent('Done')
    expect(screen.getByText(/Fixed problems/)).toHaveTextContent('In progress')
    expect(screen.getByText('Step 4 read the wrong field for the place name')).toBeInTheDocument()
  })

  it('streams the explanation, step titles and token count while the model writes', async () => {
    const draftingExplanation = sampleBuildDrafts.drafting!.explanation
    renderGeneratingPage()
    await advanceBy(sampleBuildTiming.buildStageDelayMs)
    expect(screen.getByText(/Picked the steps/)).toHaveTextContent('In progress')
    expect(screen.getByText(/^Writing… \d+ tokens$/)).toBeInTheDocument()
    expect(screen.getByText(/^This agent searches/)).not.toHaveTextContent(draftingExplanation)
    expect(screen.queryByRole('list', { name: 'Steps written so far' })).not.toBeInTheDocument()

    await advanceBy(sampleBuildTiming.buildStageDelayMs - 1)
    expect(screen.getByText(draftingExplanation)).toBeInTheDocument()
    expect(screen.getByText('Writing… 1,184 tokens')).toBeInTheDocument()
    const writtenSteps = screen.getByRole('list', { name: 'Steps written so far' })
    expect(within(writtenSteps).getAllByRole('listitem').map((stepItem) => stepItem.textContent)).toEqual(
      sampleBuildDrafts.drafting!.stepTitles.map((stepTitle, stepIndex) => `${stepIndex + 1}${stepTitle}`),
    )

    await advanceBy(1)
    expect(screen.getByText(/Fixed problems/)).toHaveTextContent('In progress')
    expect(screen.getByText(/^Fixing… \d+ tokens$/)).toBeInTheDocument()
    expect(screen.queryByText(/^Writing…/)).not.toBeInTheDocument()
    expect(screen.queryByRole('list', { name: 'Steps written so far' })).not.toBeInTheDocument()
    // Shown under the checklist and, now that its round is over, announced once.
    expect(screen.getAllByText(draftingExplanation)).toHaveLength(2)

    await advanceBy(sampleBuildTiming.buildStageDelayMs)
    expect(screen.getByText(/Checking it again/)).toHaveTextContent('In progress')
    expect(screen.queryByText(/tokens$/)).not.toBeInTheDocument()
    expect(screen.getByText(sampleBuildDrafts.repairing!.explanation)).toBeInTheDocument()
    expect(within(screen.getByRole('list', { name: 'Steps written so far' })).getAllByRole('listitem')).toHaveLength(6)
  })

  it('announces the explanation once its round is over, not while it streams', async () => {
    const buildAgentSpy = vi.spyOn(sampleBuilderBackend, 'buildAgent').mockImplementation(async (_request, onProgress) => {
      onProgress({ stage: 'drafting', message: 'Writing the steps', draft: { explanation: 'This agent sends', stepTitles: ['Search places'], outputTokens: 12345 } })
      await new Promise((resolve) => setTimeout(resolve, 100))
      onProgress({ stage: 'drafting', message: 'Writing the steps', draft: { explanation: 'This agent sends a daily summary.', stepTitles: ['Search places', 'Send'], outputTokens: 23456 } })
      await new Promise((resolve) => setTimeout(resolve, 100))
      onProgress({ stage: 'checking', message: 'No problems found' })
      return new Promise(() => {})
    })
    const { container } = renderGeneratingPage()
    const liveRegion = () => container.querySelector('.sr-only[aria-live="polite"]')!
    await advanceBy(0)
    expect(buildAgentSpy).toHaveBeenCalled()
    expect(screen.getByText('This agent sends')).toBeInTheDocument()
    expect(screen.getByText('Writing… 12,345 tokens')).toHaveAttribute('aria-hidden', 'true')
    expect(liveRegion()).toHaveTextContent(/^$/)

    await advanceBy(100)
    expect(screen.getByText('Writing… 23,456 tokens')).toBeInTheDocument()
    expect(liveRegion()).toHaveTextContent(/^$/)

    await advanceBy(100)
    expect(liveRegion()).toHaveTextContent('This agent sends a daily summary.')
    expect(screen.queryByText(/tokens$/)).not.toBeInTheDocument()
  })

  it('shows the saved agent and opens its builder when its plugins are ready', async () => {
    setSampleAgentPluginNeeds('maps-leads', [])
    renderGeneratingPage()
    await advanceBy(sampleBuildTiming.buildStageDelayMs * 5)
    expect(screen.getByText('Your agent is ready')).toBeInTheDocument()
    expect(screen.getByRole('heading', { name: 'Maps leads to WhatsApp' })).toBeInTheDocument()
    expect(screen.getByText('Send WhatsApp')).toBeInTheDocument()
    await advanceBy(openBuilderDelayMs)
    // A new agent opens its builder asking for the "Test run".
    expect(screen.getByText('Builder screen with a test run')).toBeInTheDocument()
  })

  it('builds a new chatbot and opens its own setup, not the builder or the sample chatbot', async () => {
    const buildAgentSpy = vi.spyOn(sampleBuilderBackend, 'buildAgent')
    setSampleAgentPluginNeeds(sampleBuiltChatbotId, [])
    renderGeneratingPage({ buildRequest: { description: 'Answer menu questions', kind: 'chatbot' } })
    await advanceBy(0)
    expect(buildAgentSpy).toHaveBeenCalledWith({ description: 'Answer menu questions', kind: 'chatbot' }, expect.any(Function))
    await advanceBy(sampleBuildTiming.buildStageDelayMs * 5)
    expect(screen.getByText('Chatbot ready. Opening its setup')).toBeInTheDocument()
    await advanceBy(openBuilderDelayMs)
    expect(screen.queryByText('Builder screen')).not.toBeInTheDocument()
    expect(screen.getByText(`Chatbot setup of ${sampleBuiltChatbotId}`)).toBeInTheDocument()
  })

  it('opens the setup of whichever chatbot the backend built', async () => {
    const builtChatbot = { ...readStoredAgent(sampleBuiltChatbotId), id: 'fresh-bot' }
    vi.spyOn(sampleBuilderBackend, 'buildAgent').mockResolvedValue(builtChatbot)
    setSampleAgentPluginNeeds('fresh-bot', [])
    renderGeneratingPage({ buildRequest: { description: 'Answer menu questions', kind: 'chatbot' } })
    await advanceBy(0)
    await advanceBy(openBuilderDelayMs)
    expect(screen.getByText('Chatbot setup of fresh-bot')).toBeInTheDocument()
  })

  it('opens the chat, not the setup or a test run, when the build asked a question before making any step', async () => {
    const waitingChatbot = { ...readStoredAgent(sampleBuiltChatbotId), id: 'waiting-bot', name: 'Chatbot baru' }
    vi.spyOn(sampleBuilderBackend, 'buildAgent').mockImplementation(async (_request, onProgress) => {
      onProgress({ stage: 'done', message: 'Ada pertanyaan sebelum agennya dibuat', asksFirst: true })
      return waitingChatbot
    })
    setSampleAgentPluginNeeds('waiting-bot', [])
    renderGeneratingPage({ buildRequest: { description: 'Buatkan saya chatbot', kind: 'chatbot' } })
    await advanceBy(0)
    expect(screen.getByText('A question before the agent is built. Opening the chat')).toBeInTheDocument()
    await advanceBy(openBuilderDelayMs)
    expect(screen.queryByText(/Chatbot setup of/)).not.toBeInTheDocument()
    expect(screen.getByText('Builder screen')).toBeInTheDocument()
  })

  it('holds on the plugin cards in the chat while plugins are not ready, until the user continues', async () => {
    renderGeneratingPage()
    await advanceBy(sampleBuildTiming.buildStageDelayMs * 5)
    await advanceBy(openBuilderDelayMs * 2)
    expect(screen.queryByText('Builder screen')).not.toBeInTheDocument()

    const chat = screen.getByRole('region', { name: 'Chat' })
    const setupMessage = within(chat).getByRole('group', { name: 'This agent needs 2 plugins · 0 ready' })
    expect(within(setupMessage).getByRole('article', { name: 'Google Maps Scraper' })).toHaveTextContent('Used by: Search Google Maps')
    expect(within(setupMessage).getByRole('article', { name: 'WhatsApp Cloud API' })).toHaveTextContent('Used by: Send WhatsApp')
    expect(screen.getByText('All steps ready. Set up its plugins in the chat')).toBeInTheDocument()

    fireEvent.click(within(setupMessage).getByRole('button', { name: 'Continue without them' }))
    expect(screen.getByText('Builder screen with a test run')).toBeInTheDocument()
  })

  it('says "Continue to steps" once the plugins are set up, and still waits for the click', async () => {
    setSampleAgentPluginNeeds('maps-leads', [{ pluginName: 'website-check', stepId: 'search_maps' }])
    await samplePluginsBackend.removePlugin('website-check')
    renderGeneratingPage()
    await advanceBy(sampleBuildTiming.buildStageDelayMs * 5)
    fireEvent.click(screen.getByRole('button', { name: 'Install Website Check' }))
    await advanceBy(0)
    expect(screen.getByRole('group', { name: 'This agent needs 1 plugin · 1 ready' })).toBeInTheDocument()
    await advanceBy(openBuilderDelayMs * 2)
    expect(screen.queryByText('Builder screen')).not.toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'Continue to steps' }))
    expect(screen.getByText('Builder screen with a test run')).toBeInTheDocument()
  })

  it('builds nothing when opened without a request and links back to New agent', async () => {
    const buildAgentSpy = vi.spyOn(sampleBuilderBackend, 'buildAgent')
    renderGeneratingPage(null)
    await advanceBy(0)
    expect(buildAgentSpy).not.toHaveBeenCalled()
    expect(screen.getByRole('heading', { name: 'Nothing to build yet' })).toBeInTheDocument()
    expect(screen.queryByText(/Find cafes in Bandar Lampung/)).not.toBeInTheDocument()
    fireEvent.click(screen.getByRole('link', { name: 'Describe a new agent' }))
    expect(screen.getByText('New agent screen')).toBeInTheDocument()
  })

  it('links to Connections when no model key is set up', async () => {
    await sampleCredentialsBackend.deleteApiKey('openai')
    renderGeneratingPage()
    await advanceBy(0)
    expect(screen.getByRole('alert')).toHaveTextContent('Connect a model to build agents')
    fireEvent.click(screen.getByRole('link', { name: 'Choose a model in Connections' }))
    expect(screen.getByText('Connections screen')).toBeInTheDocument()
  })

  it('offers Try again after other failures', async () => {
    const buildAgentSpy = vi.spyOn(sampleBuilderBackend, 'buildAgent').mockRejectedValueOnce(new BackendError('workflow', 'The model returned an invalid flow'))
    renderGeneratingPage()
    await advanceBy(0)
    expect(screen.getByRole('alert')).toHaveTextContent('The model returned an invalid flow')
    fireEvent.click(screen.getByRole('button', { name: 'Try again' }))
    await advanceBy(0)
    expect(screen.queryByRole('alert')).not.toBeInTheDocument()
    expect(buildAgentSpy).toHaveBeenCalledTimes(2)
  })

  it('says in plain words what to do when the model could not write a working agent', async () => {
    const backendError = toBackendError({
      code: 'draft_not_valid',
      message: 'the AI model could not write a working agent for this request.',
      details: { problem: 'invalid YAML workflow document: line 3 column 8' },
    })
    const buildAgentSpy = vi.spyOn(sampleBuilderBackend, 'buildAgent').mockRejectedValueOnce(backendError)
    renderGeneratingPage()
    await advanceBy(0)
    const notice = screen.getByRole('alert')
    expect(notice).toHaveTextContent('The AI model could not write a working agent for this job. Try again, describe the job in fewer steps, or choose a stronger model in Connections')
    // The technical reason is there for support, folded away.
    expect(screen.getByText('Technical details').closest('details')).not.toHaveAttribute('open')
    expect(notice).toHaveTextContent('invalid YAML workflow document: line 3 column 8')
    expect(screen.getByRole('link', { name: 'Choose a model in Connections' })).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'Try again' }))
    await advanceBy(0)
    expect(buildAgentSpy).toHaveBeenCalledTimes(2)
  })
})
