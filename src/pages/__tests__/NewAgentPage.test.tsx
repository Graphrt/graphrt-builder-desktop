import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { MemoryRouter, Route, Routes, useLocation } from 'react-router-dom'
import { BackendError } from '@/api/client'
import { resetSampleCredentials, sampleCredentialsBackend } from '@/api/sampleBackend/credentials'
import mapsWhatsAppTemplate from '@/pages/new-agent/mapsWhatsAppTemplate.json'
import { agentTemplates, jobDescriptionPlaceholder, newAgentTemplatePath } from '@/pages/new-agent/agentTemplates'
import { resetSamplePlugins, samplePluginsBackend } from '@/api/sampleBackend/plugins'
import { setHostKindForTests, webHost } from '@/host'
import { setLocale } from '@/i18n'
import { agentPath, agentRoutePatterns, connectionsTabPath, routePaths } from '@/routes'
import { createFakeWindowDragDrop, dropBrowserFiles, placeElement } from '@/test/fileDropTestUtils'
import { NewAgentPage } from '../NewAgentPage'
import { chooseOption, optionGroups } from '@/test/selectUtils'
import userEvent from '@testing-library/user-event'

/** Stand-in for screen 03 that shows the router state it received. */
function GeneratingStandIn() {
  const location = useLocation()
  return <p>Generating screen {JSON.stringify(location.state)}</p>
}

function ChatbotSetupStandIn() {
  const location = useLocation()
  return <p>Chatbot setup screen {JSON.stringify(location.state)}</p>
}

function TestFormStandIn() {
  const location = useLocation()
  return <p>Test form of {location.pathname === agentPath('testRun', 'agent-7') ? 'agent-7' : location.pathname}</p>
}

const mapsWhatsAppTitle = 'Find businesses on Maps and message them on WhatsApp'

function renderNewAgentPage(initialEntry: string = routePaths.describeAgent) {
  return render(
    <MemoryRouter initialEntries={[initialEntry]}>
      <Routes>
        <Route path={routePaths.describeAgent} element={<NewAgentPage />} />
        <Route path={routePaths.generating} element={<GeneratingStandIn />} />
        <Route path={routePaths.chatbotSetup} element={<ChatbotSetupStandIn />} />
        <Route path={connectionsTabPath('models')} element={<p>Connections screen</p>} />
        <Route path={agentRoutePatterns.testRun} element={<TestFormStandIn />} />
      </Routes>
    </MemoryRouter>,
  )
}

describe('NewAgentPage', () => {
  beforeEach(() => {
    resetSampleCredentials()
    resetSamplePlugins()
  })
  afterEach(() => {
    vi.restoreAllMocks()
    setHostKindForTests(null)
    setLocale('en')
  })

  it('starts with an empty prompt, the example as placeholder, kind pills and templates', async () => {
    renderNewAgentPage()
    expect(screen.getByRole('heading', { name: 'What should your agent do?' })).toBeInTheDocument()
    // One box, no kind pills in front: Graphrt decides unless the person opens "Advanced options".
    expect(screen.getByRole('radio', { name: 'Let Graphrt decide' })).toBeChecked()
    expect(screen.getByText('Advanced options').closest('details')).not.toHaveAttribute('open')
    const prompt = screen.getByLabelText('Describe the job')
    expect(prompt).toHaveValue('')
    expect(prompt).toHaveAttribute('placeholder', jobDescriptionPlaceholder())
    expect(screen.getByRole('button', { name: 'Build agent' })).toBeDisabled()
    expect(screen.getByRole('button', { name: /Customer chatbot/ })).toBeInTheDocument()
    expect(screen.getByText('Runs on this computer')).toBeInTheDocument()
    expect(await screen.findByRole('combobox', { name: 'Model for new agents' })).toHaveTextContent('gpt-4o-mini')
  })

  it('explains every kind of agent in a hint on hover, on keyboard focus and after a tap', async () => {
    renderNewAgentPage()
    const kinds = ['Let Graphrt decide', 'Do a task', 'Answer customers', 'Chain agents', 'Agent team']
    // Closed until asked for, yet every choice is described by its own hint for screen readers.
    expect(screen.queryByRole('tooltip')).not.toBeInTheDocument()
    for (const kind of kinds) {
      expect(screen.getByRole('radio', { name: kind }).getAttribute('aria-describedby')).toBeTruthy()
    }
    const hintOf = (kind: string) => document.getElementById(screen.getByRole('radio', { name: kind }).getAttribute('aria-describedby') ?? '')

    // Pointer over a choice shows its hint; leaving hides it.
    const chainLabel = screen.getByText('Chain agents')
    fireEvent.mouseEnter(chainLabel)
    expect(screen.getByRole('tooltip')).toHaveTextContent('Does the job in stages')
    expect(screen.getByRole('tooltip')).toBe(hintOf('Chain agents'))
    fireEvent.mouseLeave(chainLabel)
    expect(screen.queryByRole('tooltip')).not.toBeInTheDocument()

    // Keyboard focus shows it, Escape closes it, and it stays closed until focus moves.
    fireEvent.focus(screen.getByRole('radio', { name: 'Agent team' }))
    expect(screen.getByRole('tooltip')).toHaveTextContent('Splits the job between several agents')
    fireEvent.keyDown(screen.getByRole('radio', { name: 'Agent team' }), { key: 'Escape' })
    expect(screen.queryByRole('tooltip')).not.toBeInTheDocument()

    // A tap picks the choice and shows its hint; a press outside the choices closes it.
    fireEvent.click(screen.getByRole('radio', { name: 'Answer customers' }))
    expect(screen.getByRole('radio', { name: 'Answer customers' })).toBeChecked()
    expect(screen.getByRole('tooltip')).toHaveTextContent('A chatbot that replies to each message')
    fireEvent.pointerDown(screen.getByRole('heading', { name: 'What should your agent do?' }))
    expect(screen.queryByRole('tooltip')).not.toBeInTheDocument()

    // Each hint is its own text.
    const texts = kinds.map((kind) => hintOf(kind)?.textContent ?? '')
    expect(new Set(texts).size).toBe(kinds.length)
    expect(texts.every((text) => text.length > 0)).toBe(true)
    // Let the page finish loading (model, plugin templates) before the test ends.
    expect(await screen.findByRole('combobox', { name: 'Model for new agents' })).toBeInTheDocument()
  })

  it('says where the agent runs: this computer in the app, the team server in Studio', () => {
    renderNewAgentPage()
    expect(screen.getByText('Runs on this computer')).toBeInTheDocument()
    cleanup()
    setHostKindForTests('web')
    vi.spyOn(webHost, 'invoke').mockRejectedValue(new Error('no team server in this test'))
    vi.spyOn(webHost, 'listen').mockResolvedValue(() => {})
    renderNewAgentPage()
    expect(screen.getByText('Runs on the team server')).toBeInTheDocument()
    expect(screen.queryByText('Runs on this computer')).not.toBeInTheDocument()
    cleanup()
    setLocale('id')
    renderNewAgentPage()
    expect(screen.getByText('Jalan di server tim')).toBeInTheDocument()
  })

  it('lists the agents that already exist in the sidebar instead of saying there are none', async () => {
    renderNewAgentPage()
    expect(await screen.findByText('Maps leads to WhatsApp')).toBeInTheDocument()
    expect(screen.queryByText(/No agents yet/)).not.toBeInTheDocument()
  })

  it('shows the real default model on the chip', async () => {
    vi.spyOn(sampleCredentialsBackend, 'getDefaultModel').mockResolvedValue({ provider: 'deepseek', name: 'deepseek-flash' })
    renderNewAgentPage()
    expect(screen.getByText('Checking model…')).toBeInTheDocument()
    expect(await screen.findByRole('combobox', { name: 'Model for new agents' })).toHaveTextContent('deepseek-flash')
  })

  it('lists every model of each connected provider and switches between them', async () => {
    await sampleCredentialsBackend.setApiKey('deepseek', 'sk-deepseek')
    await sampleCredentialsBackend.setDefaultModel({ provider: 'deepseek', name: 'deepseek-flash' })
    const setDefaultModelSpy = vi.spyOn(sampleCredentialsBackend, 'setDefaultModel')
    renderNewAgentPage()

    const picker = await screen.findByRole('combobox', { name: 'Model for new agents' })
    await waitFor(async () => expect((await optionGroups(userEvent.setup(), picker)).map((group) => group.label)).toEqual(['DeepSeek', 'OpenAI', 'Ollama']))
    expect((await optionGroups(userEvent.setup(), picker))[1].options).toEqual(['gpt-4.1', 'gpt-4.1-mini', 'gpt-4o', 'gpt-4o-mini', 'gpt-5.4', 'gpt-5.4-mini', 'gpt-6-luna'])
    await chooseOption(picker, 'openai:gpt-4.1')

    await waitFor(() => expect(setDefaultModelSpy).toHaveBeenCalledWith({ provider: 'openai', name: 'gpt-4.1' }))
    await waitFor(() => expect(screen.getByRole('combobox', { name: 'Model for new agents' })).toHaveTextContent('gpt-4.1'))
  })

  it('lists a turned-on Claude Code under its own group with CLI default first', async () => {
    await sampleCredentialsBackend.setLocalCliEnabled('claude-code-cli', true)
    await sampleCredentialsBackend.setDefaultModel({ provider: 'claude-code-cli', name: 'default' })
    renderNewAgentPage()

    const picker = await screen.findByRole('combobox', { name: 'Model for new agents' })
    await waitFor(async () => expect((await optionGroups(userEvent.setup(), picker)).map((group) => group.label)).toEqual(['Claude Code (on this computer)', 'OpenAI', 'Ollama']))
    expect((await optionGroups(userEvent.setup(), picker))[0].options).toEqual([
      'Claude Code · CLI default',
      'Claude Code · sonnet',
      'Claude Code · opus',
      'Claude Code · haiku',
    ])
    expect(picker).toHaveTextContent('Claude Code · CLI default')
  })

  it('links the chip to Connections when no model is connected', async () => {
    vi.spyOn(sampleCredentialsBackend, 'getDefaultModel').mockRejectedValue(new BackendError('missing_credentials', 'a model provider'))
    renderNewAgentPage()
    fireEvent.click(await screen.findByRole('link', { name: 'Connect a model' }))
    expect(screen.getByText('Connections screen')).toBeInTheDocument()
  })

  it('fills the prompt and kind from a template without building anything', () => {
    renderNewAgentPage()
    const prompt = screen.getByLabelText('Describe the job')
    fireEvent.click(screen.getByRole('button', { name: /Customer chatbot/ }))
    expect(prompt).toHaveValue('Answer WhatsApp questions from your menu and price list, pass orders to you')
    expect(screen.getByRole('radio', { name: 'Answer customers' })).toBeChecked()
    expect(prompt).toHaveFocus()
    expect(screen.queryByText(/Chatbot setup screen/)).not.toBeInTheDocument()

    fireEvent.click(screen.getByRole('button', { name: /Invoice reminders/ }))
    expect(prompt).toHaveValue('Find unpaid rows in a sheet and email a polite reminder')
    expect(screen.getByRole('radio', { name: 'Do a task' })).toBeChecked()
    fireEvent.click(screen.getByRole('button', { name: 'Build agent' }))
    expect(screen.getByText(/Generating screen/)).toHaveTextContent(
      JSON.stringify({ buildRequest: { description: 'Find unpaid rows in a sheet and email a polite reminder', kind: 'task' } }),
    )
  })

  it('makes a ready-made agent of a plugin at once and opens its test form, without the builder', async () => {
    vi.spyOn(samplePluginsBackend, 'listPluginTemplates').mockResolvedValue([
      { plugin: 'document-templates', pluginDisplayName: 'Document Templates', id: 'make-invoice', title: 'Make an invoice', description: 'An invoice as a PDF', prompt: '', readyToUse: true, language: 'en' },
      { plugin: 'document-templates', pluginDisplayName: 'Document Templates', id: 'buat-invoice', title: 'Buat invoice', description: 'Invoice sebagai PDF', prompt: '', readyToUse: true, language: 'id' },
    ])
    const create = vi.spyOn(samplePluginsBackend, 'createAgentFromPluginTemplate').mockResolvedValue({
      id: 'agent-7',
      name: 'Make an invoice',
      kind: 'task',
      description: 'An invoice as a PDF',
      flowYaml: '',
      status: 'draft',
      currentVersion: 1,
      createdAt: '2026-11-27T00:00:00Z',
      updatedAt: '2026-11-27T00:00:00Z',
    })
    renderNewAgentPage()
    const card = await screen.findByRole('button', { name: /Make an invoice/ })
    expect(within(card).getByText('Ready to use')).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: /Buat invoice/ })).not.toBeInTheDocument()

    fireEvent.click(card)
    expect(await screen.findByText('Test form of agent-7')).toBeInTheDocument()
    expect(create).toHaveBeenCalledWith('document-templates', 'make-invoice')
    expect(screen.queryByText(/Generating screen/)).not.toBeInTheDocument()
  })

  it('shows a ready-made agent that needs another plugin with what is missing, and offers it once the plugin is installed', async () => {
    const waiting = { plugin: 'short-video', pluginDisplayName: 'Short Video', id: 'make-short-video-3d', title: 'Make a short video with 3D layers', description: 'Draws 3D scenes', prompt: '', readyToUse: true, language: 'en', missingPlugins: [{ name: 'telegram-bot', displayName: 'Telegram Bot' }] }
    vi.spyOn(samplePluginsBackend, 'listPluginTemplates').mockResolvedValueOnce([waiting]).mockResolvedValue([{ ...waiting, missingPlugins: [] }])
    const create = vi.spyOn(samplePluginsBackend, 'createAgentFromPluginTemplate')
    renderNewAgentPage()

    // Named, not clickable: nothing can be made while the plugin is missing.
    const card = await screen.findByRole('article', { name: 'Make a short video with 3D layers' })
    expect(within(card).getByText(/Telegram Bot, not installed yet/)).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: /Make a short video with 3D layers/ })).not.toBeInTheDocument()

    // The Plugins page's own install: first the approval, then the install.
    // The button waits for the plugin catalog (it says what the plugin asks for), so wait for it too.
    await waitFor(() => expect(within(card).getByRole('button', { name: 'Install Telegram Bot' })).toBeEnabled())
    fireEvent.click(within(card).getByRole('button', { name: 'Install Telegram Bot' }))
    expect(within(card).getByRole('group', { name: 'Install Telegram Bot?' })).toBeInTheDocument()
    fireEvent.click(within(card).getByRole('button', { name: 'Confirm install Telegram Bot' }))

    const ready = await screen.findByRole('button', { name: /Make a short video with 3D layers/ })
    expect(within(ready).getByText('Ready to use')).toBeInTheDocument()
    expect(screen.queryByRole('article', { name: 'Make a short video with 3D layers' })).not.toBeInTheDocument()
    expect(create).not.toHaveBeenCalled()
    const installed = await samplePluginsBackend.listInstalledPlugins()
    expect(installed.map((plugin) => plugin.name)).toContain('telegram-bot')
  })

  it('says why a ready-made agent could not be made and stays on the page', async () => {
    vi.spyOn(samplePluginsBackend, 'listPluginTemplates').mockResolvedValue([
      { plugin: 'document-templates', pluginDisplayName: 'Document Templates', id: 'make-invoice', title: 'Make an invoice', description: 'An invoice as a PDF', prompt: '', readyToUse: true },
    ])
    renderNewAgentPage()
    fireEvent.click(await screen.findByRole('button', { name: /Make an invoice/ }))
    expect(await screen.findByRole('alert')).toHaveTextContent(/Could not make Make an invoice/)
    expect(screen.getByLabelText('Describe the job')).toHaveValue('')
    expect(screen.getByRole('button', { name: /Make an invoice/ })).toBeEnabled()
  })

  it('builds a task agent by passing the request to the generating screen', () => {
    renderNewAgentPage()
    fireEvent.change(screen.getByLabelText('Describe the job'), { target: { value: '  Send invoice reminders  ' } })
    fireEvent.click(screen.getByRole('button', { name: 'Build agent' }))
    expect(screen.getByText(/Generating screen/)).toHaveTextContent(JSON.stringify({ buildRequest: { description: 'Send invoice reminders', kind: null } }))
  })

  it('offers one choice of how to build, with the cost of each, and sends the lower-cost mode only when picked', async () => {
    renderNewAgentPage()
    const best = await screen.findByRole('radio', { name: /Best result/ })
    const lower = screen.getByRole('radio', { name: /Lower cost/ })
    // The good mode is the default; each shows what a build without example files costs.
    expect(best).toBeChecked()
    expect(screen.getByRole('group', { name: 'How to build it' })).toHaveTextContent('about Rp 8.000 – Rp 20.000 per build')
    expect(screen.getByRole('group', { name: 'How to build it' })).toHaveTextContent('about Rp 2.000 – Rp 6.000 per build')
    // With an example file the estimates of a build from example files show.
    fireEvent.change(screen.getByLabelText('Choose files to attach'), { target: { files: [new File(['a'], 'summary.xlsx')] } })
    fireEvent.change(screen.getByLabelText('Describe the job'), { target: { value: 'Monthly report per brand' } })
    await waitFor(() => expect(screen.getByRole('group', { name: 'How to build it' })).toHaveTextContent('about Rp 7.000 – Rp 26.000 per build'))
    expect(screen.getByRole('group', { name: 'How to build it' })).toHaveTextContent('about Rp 30.000 – Rp 45.000 per build')
    fireEvent.click(lower)
    expect(lower).toBeChecked()
    await waitFor(() => expect(screen.getByRole('combobox', { name: 'What is summary.xlsx for?' })).toHaveAttribute('data-value', 'example'))
    fireEvent.click(screen.getByRole('button', { name: 'Build agent' }))
    expect(screen.getByText(/Generating screen/)).toHaveTextContent(
      JSON.stringify({ buildRequest: { description: 'Monthly report per brand', kind: null, exampleFiles: ['summary.xlsx'], mode: 'economy' } }),
    )
  })

  it('shows no choice of how to build when nothing can be chosen (another model, or the router lacks the cheaper models)', async () => {
    const { sampleBuilderBackend } = await import('@/api/sampleBackend/builder')
    vi.spyOn(sampleBuilderBackend, 'listBuildModes').mockResolvedValue({ default: 'good', modes: [] })
    renderNewAgentPage()
    fireEvent.change(screen.getByLabelText('Describe the job'), { target: { value: 'Send invoice reminders' } })
    await waitFor(() => expect(sampleBuilderBackend.listBuildModes).toHaveBeenCalled())
    expect(screen.queryByRole('group', { name: 'How to build it' })).not.toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'Build agent' }))
    expect(screen.getByText(/Generating screen/)).toHaveTextContent(JSON.stringify({ buildRequest: { description: 'Send invoice reminders', kind: null } }))
  })

  it('sends attached files with their roles for a task agent, and only for a task agent', async () => {
    renderNewAgentPage()
    fireEvent.change(screen.getByLabelText('Choose files to attach'), {
      target: { files: [new File(['a'], 'summary.xlsx'), new File(['b'], 'last.pptx')] },
    })
    expect(await screen.findByRole('button', { name: 'Remove last.pptx' })).toBeInTheDocument()
    fireEvent.click(screen.getByRole('radio', { name: 'Answer customers' }))
    expect(screen.queryByRole('list', { name: 'Attached files' })).not.toBeInTheDocument()
    fireEvent.click(screen.getByRole('radio', { name: 'Do a task' }))
    fireEvent.change(screen.getByLabelText('Describe the job'), { target: { value: 'Monthly report per brand' } })
    await waitFor(() => expect(screen.getByRole('combobox', { name: 'What is summary.xlsx for?' })).toHaveAttribute('data-value', 'example'))
    fireEvent.click(screen.getByRole('button', { name: 'Build agent' }))
    expect(screen.getByText(/Generating screen/)).toHaveTextContent(
      JSON.stringify({ buildRequest: { description: 'Monthly report per brand', kind: 'task', exampleFiles: ['summary.xlsx', 'last.pptx'] } }),
    )
  })

  it('asks what a document is for and builds only after the person chose, then sends it as background or knowledge', async () => {
    renderNewAgentPage()
    fireEvent.change(screen.getByLabelText('Describe the job'), { target: { value: 'Write cover letters' } })
    fireEvent.change(screen.getByLabelText('Choose files to attach'), { target: { files: [new File(['a'], 'cv.pdf'), new File(['b'], 'prices.xlsx')] } })
    const cvRole = await screen.findByRole('combobox', { name: 'What is cv.pdf for?' })
    await waitFor(() => expect(cvRole).toBeEnabled())
    expect(cvRole).toHaveValue('')
    expect(screen.getByText(/^What should the builder do with cv\.pdf\? Pick one so nothing is assumed\./)).toBeInTheDocument()
    expect(screen.getByText('Choose what the attached file is for to continue')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Build agent' })).toBeDisabled()

    await chooseOption(cvRole, 'context')
    await chooseOption(screen.getByRole('combobox', { name: 'What is prices.xlsx for?' }), 'knowledge')
    expect(screen.getByRole('button', { name: 'Build agent' })).toBeEnabled()
    fireEvent.click(screen.getByRole('button', { name: 'Build agent' }))
    expect(screen.getByText(/Generating screen/)).toHaveTextContent(
      JSON.stringify({ buildRequest: { description: 'Write cover letters', kind: null, contextFiles: ['cv.pdf'], knowledgeFiles: ['prices.xlsx'] } }),
    )
  })

  it('takes files dropped on the prompt box without clicking anything first', async () => {
    renderNewAgentPage()
    const dropArea = screen.getByRole('group', { name: /Drop files/ })
    dropBrowserFiles(dropArea, [new File(['a'], 'summary.xlsx'), new File(['b'], 'virus.exe')])
    expect(await screen.findByRole('button', { name: 'Remove summary.xlsx' })).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Remove virus.exe' })).not.toBeInTheDocument()
    expect(screen.getByText(/virus\.exe is not/)).toBeInTheDocument()
  })

  it('takes a file dropped beside the form (outside the page content), so the browser never opens it', async () => {
    renderNewAgentPage()
    const dropEvent = new Event('drop', { bubbles: true, cancelable: true }) as Event & { dataTransfer: unknown }
    const file = new File(['a'], 'price list.pdf')
    dropEvent.dataTransfer = { files: [file], items: [{ kind: 'file', getAsFile: () => file }], types: ['Files'], dropEffect: 'none' }
    const overEvent = new Event('dragover', { bubbles: true, cancelable: true }) as Event & { dataTransfer: unknown }
    overEvent.dataTransfer = dropEvent.dataTransfer
    document.body.dispatchEvent(overEvent)
    expect(overEvent.defaultPrevented).toBe(true)
    document.body.dispatchEvent(dropEvent)
    expect(dropEvent.defaultPrevented).toBe(true)
    expect(await screen.findByRole('button', { name: 'Remove price list.pdf' })).toBeInTheDocument()
  })

  it('stops listening to the page when it closes: a later drop elsewhere is left to the browser', async () => {
    const { unmount } = renderNewAgentPage()
    unmount()
    const overEvent = new Event('dragover', { bubbles: true, cancelable: true }) as Event & { dataTransfer: unknown }
    overEvent.dataTransfer = { files: [], items: [], types: ['Files'], dropEffect: 'none' }
    document.body.dispatchEvent(overEvent)
    expect(overEvent.defaultPrevented).toBe(false)
  })

  it('keeps saying why a dropped file was left out after the drop, until it is dismissed', async () => {
    renderNewAgentPage()
    dropBrowserFiles(screen.getByLabelText('Describe the job'), [new File(['a'], 'logo.png')])
    const notice = await screen.findByRole('alert')
    expect(notice).toHaveTextContent(/logo\.png is not/)
    fireEvent.click(within(notice).getByRole('button', { name: 'Dismiss' }))
    expect(screen.queryByText(/logo\.png is not/)).not.toBeInTheDocument()
  })

  it('takes a desktop drop anywhere on the window, not only over the form', async () => {
    const windowDrop = createFakeWindowDragDrop()
    render(
      <windowDrop.Provider>
        <MemoryRouter initialEntries={[routePaths.describeAgent]}>
          <Routes>
            <Route path={routePaths.describeAgent} element={<NewAgentPage />} />
          </Routes>
        </MemoryRouter>
      </windowDrop.Provider>,
    )
    const dropArea = screen.getByRole('group', { name: /Drop files/ })
    placeElement(dropArea, { left: 240, top: 100, width: 700, height: 800 })
    // Over the sidebar, left of the page content.
    windowDrop.drop(['/home/ana/Documents/summary.xlsx'], { x: 20, y: 400 })
    expect(await screen.findByRole('button', { name: 'Remove summary.xlsx' })).toBeInTheDocument()
  })

  it('takes files dropped anywhere on the page, the template cards included, not only on the prompt form', async () => {
    renderNewAgentPage()
    const dropArea = screen.getByRole('group', { name: /Drop files/ })
    // The whole page content is the drop area: the form and the templates below it.
    expect(dropArea).toContainElement(screen.getByLabelText('Describe the job'))
    expect(dropArea).toContainElement(screen.getByRole('region', { name: 'Templates' }))
    dropBrowserFiles(screen.getByRole('region', { name: 'Templates' }), [new File(['a'], 'summary.xlsx')])
    expect(await screen.findByRole('button', { name: 'Remove summary.xlsx' })).toBeInTheDocument()
  })

  it('builds a new chatbot from "Answer customers" instead of opening the sample chatbot, and needs a description', () => {
    renderNewAgentPage()
    fireEvent.click(screen.getByRole('radio', { name: 'Answer customers' }))
    expect(screen.getByRole('radio', { name: 'Answer customers' })).toBeChecked()
    fireEvent.change(screen.getByLabelText('Describe the job'), { target: { value: '  ' } })
    expect(screen.getByRole('button', { name: 'Build agent' })).toBeDisabled()
    fireEvent.change(screen.getByLabelText('Describe the job'), { target: { value: 'Answer menu questions' } })
    fireEvent.click(screen.getByRole('button', { name: 'Build agent' }))
    expect(screen.queryByText(/Chatbot setup screen/)).not.toBeInTheDocument()
    expect(screen.getByText(/Generating screen/)).toHaveTextContent(JSON.stringify({ buildRequest: { description: 'Answer menu questions', kind: 'chatbot' } }))
  })

  it.each([
    ['Chain agents', 'chain'],
    ['Agent team', 'team'],
  ])('builds a new agent for "%s" instead of opening a sample screen', (kindLabel, kind) => {
    renderNewAgentPage()
    fireEvent.click(screen.getByRole('radio', { name: kindLabel }))
    fireEvent.change(screen.getByLabelText('Describe the job'), { target: { value: 'Research, then write a summary' } })
    fireEvent.click(screen.getByRole('button', { name: 'Build agent' }))
    expect(screen.getByText(/Generating screen/)).toHaveTextContent(JSON.stringify({ buildRequest: { description: 'Research, then write a summary', kind } }))
  })

  it('lists the Maps → WhatsApp template first, with what it needs', () => {
    renderNewAgentPage()
    const gallery = screen.getByRole('region', { name: 'Templates' })
    const cards = within(gallery).getAllByRole('button')
    expect(cards).toHaveLength(agentTemplates.length)
    expect(cards[0]).toHaveAccessibleName(expect.stringContaining(mapsWhatsAppTitle))
    expect(within(cards[0]).getByText('Google Maps scraper')).toBeInTheDocument()
    expect(within(cards[0]).getByText('WhatsApp (personal)')).toBeInTheDocument()
    expect(within(cards[0]).getByText(/You'll need: WhatsApp linked by QR/)).toBeInTheDocument()
    expect(within(cards[0]).getByText('Google Maps · WhatsApp · Approval')).toBeInTheDocument()
  })

  it('gives every template need chips and a setup note', () => {
    renderNewAgentPage()
    for (const card of within(screen.getByRole('region', { name: 'Templates' })).getAllByRole('button')) {
      expect(within(card).getByText(/^You'll need: /)).toBeInTheDocument()
    }
    expect(agentTemplates.every((template) => template.needs.length > 0)).toBe(true)
  })

  it('fills the editable prompt with the full Maps → WhatsApp brief and keeps the task kind', () => {
    renderNewAgentPage()
    fireEvent.click(screen.getByRole('radio', { name: 'Agent team' }))
    fireEvent.click(screen.getByRole('button', { name: new RegExp(mapsWhatsAppTitle) }))
    const prompt = screen.getByLabelText('Describe the job')
    expect(prompt).toHaveValue(mapsWhatsAppTemplate.prompt)
    expect(screen.getByRole('radio', { name: 'Do a task' })).toBeChecked()

    fireEvent.change(prompt, { target: { value: `${mapsWhatsAppTemplate.prompt} Only on weekdays.` } })
    fireEvent.click(screen.getByRole('button', { name: 'Build agent' }))
    expect(screen.getByText(/Generating screen/)).toHaveTextContent('Only on weekdays.')
  })

  it('asks for the steps the builder needs in the Maps → WhatsApp brief', () => {
    for (const phrase of ['google-maps-scraper', 'whatsapp-web', 'state-store', 'random pause', 'Ask me before sending', 'no spam', 'run report', 'never more than 20']) {
      expect(mapsWhatsAppTemplate.prompt).toContain(phrase)
    }
  })

  it('opens with a template picked from ?template=', () => {
    renderNewAgentPage(newAgentTemplatePath('maps-whatsapp'))
    expect(screen.getByLabelText('Describe the job')).toHaveValue(mapsWhatsAppTemplate.prompt)
    expect(screen.getByRole('radio', { name: 'Do a task' })).toBeChecked()
  })

  it('ignores an unknown ?template=', () => {
    renderNewAgentPage(newAgentTemplatePath('no-such-template'))
    expect(screen.getByLabelText('Describe the job')).toHaveValue('')
  })
})

describe('NewAgentPage when the default model is being shut down', () => {
  beforeEach(() => resetSampleCredentials())
  afterEach(() => localStorage.removeItem('graphrt.sample.today'))

  it('shows the note, the picker shows the model really used, and only the switch changes the saved default', async () => {
    localStorage.setItem('graphrt.sample.today', '2027-01-20')
    renderNewAgentPage()
    expect(await screen.findByText('This build uses gpt-5.4-mini because gpt-4o-mini, your default model, was shut down.')).toBeInTheDocument()
    await waitFor(() => expect(screen.getByRole('combobox', { name: 'Model for new agents' })).toHaveTextContent('gpt-5.4-mini'))
    expect(await sampleCredentialsBackend.getDefaultModel()).toEqual({ provider: 'openai', name: 'gpt-4o-mini' })
    fireEvent.click(screen.getByRole('button', { name: 'Switch to gpt-5.4-mini' }))
    await waitFor(() => expect(screen.getByRole('combobox', { name: 'Model for new agents' })).toHaveTextContent('gpt-5.4-mini'))
    await waitFor(() => expect(screen.queryByText(/your default model, was shut down/)).not.toBeInTheDocument())
  })

  it('takes the note away when another model is picked in the picker', async () => {
    localStorage.setItem('graphrt.sample.today', '2027-01-20')
    renderNewAgentPage()
    expect(await screen.findByText(/your default model, was shut down/)).toBeInTheDocument()
    await sampleCredentialsBackend.setDefaultModel({ provider: 'openai', name: 'gpt-4o-mini' })
    const { setDefaultModel } = await import('@/api/credentials')
    await setDefaultModel({ provider: 'openai', name: 'gpt-5.4' })
    await waitFor(() => expect(screen.queryByText(/your default model, was shut down/)).not.toBeInTheDocument())
    expect(screen.getByRole('combobox', { name: 'Model for new agents' })).toHaveTextContent('gpt-5.4')
  })
})
