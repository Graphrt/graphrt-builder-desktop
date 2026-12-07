import { render, screen } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { BackendError } from '@/api/client'
import { resetSampleAgents, sampleAgentsBackend } from '@/api/sampleBackend/agents'
import { resetSamplePlugins, setSampleInstalledPlugin } from '@/api/sampleBackend/plugins'
import { agentPath, capabilitiesPath, chatbotSetupPath } from '@/routes'
import { Sidebar } from './Sidebar'

function renderSidebar(props: Parameters<typeof Sidebar>[0]) {
  return render(
    <MemoryRouter>
      <Sidebar {...props} />
    </MemoryRouter>,
  )
}

describe('Sidebar', () => {
  beforeEach(() => {
    resetSampleAgents()
    resetSamplePlugins()
  })
  afterEach(() => vi.restoreAllMocks())

  it('marks the active nav item as the current page', async () => {
    renderSidebar({ activeNav: 'runs' })
    expect(screen.getByRole('link', { name: 'Runs' })).toHaveAttribute('aria-current', 'page')
    expect(screen.getByRole('link', { name: 'Home' })).not.toHaveAttribute('aria-current')
    await screen.findByRole('link', { name: /Maps leads to WhatsApp/ })
  })

  it('shows the empty message before any agent exists', () => {
    renderSidebar({ agents: { kind: 'empty' } })
    expect(screen.getByText('No agents yet. Your first one will show up here')).toBeInTheDocument()
  })

  it('shows a highlighted draft agent with its status', () => {
    renderSidebar({ agents: { kind: 'draft', name: 'Maps leads to WhatsApp', status: 'Draft · not tested yet', agentId: 'abc' } })
    expect(screen.getByText('Draft · not tested yet')).toBeInTheDocument()
    expect(screen.getByRole('link', { name: /Maps leads to WhatsApp/ })).toHaveAttribute('href', agentPath('builder', 'abc'))
  })

  it('loads all agents with kind labels and links them to their builder', async () => {
    renderSidebar({ agents: { kind: 'list', activeAgentId: 'leads-recap' } })
    expect(screen.getByText('Loading agents…')).toBeInTheDocument()
    const activeAgentLink = await screen.findByRole('link', { name: /Leads to sales recap/ })
    expect(activeAgentLink).toHaveAttribute('aria-current', 'page')
    expect(activeAgentLink).toHaveAttribute('href', agentPath('builder', 'leads-recap'))
    expect(screen.getByText('Chatbot')).toBeInTheDocument()
  })

  it('opens a chatbot in its setup, where a business owner tries it and sets its channels, not in the builder', async () => {
    renderSidebar({ agents: { kind: 'list' } })
    const chatbotLink = await screen.findByRole('link', { name: /Catering assistant/ })
    expect(chatbotLink).toHaveAttribute('href', chatbotSetupPath('catering-assistant'))
  })

  it('shows a quiet message when agents cannot be loaded', async () => {
    vi.spyOn(sampleAgentsBackend, 'listAgents').mockRejectedValue(new BackendError('database', 'locked'))
    renderSidebar({ agents: { kind: 'list' } })
    expect(await screen.findByText('Could not load agents')).toBeInTheDocument()
  })

  it('shows the given runner line in the browser preview', async () => {
    renderSidebar({ runnerStatus: 'Online · OpenAI connected' })
    expect(screen.getByText('Online · OpenAI connected')).toBeInTheDocument()
    await screen.findByRole('link', { name: /Maps leads to WhatsApp/ })
  })

  it('hides the inbox count when there is nothing waiting', async () => {
    renderSidebar({ inboxCount: 0 })
    expect(screen.getByRole('link', { name: 'Inbox' })).toHaveTextContent(/^Inbox$/)
    await screen.findByRole('link', { name: /Maps leads to WhatsApp/ })
  })

  it('adds the runs waiting for approval to the Inbox count', async () => {
    renderSidebar({})
    // 3 chats wait for you and 1 run waits for approval in the sample data.
    expect(await screen.findByRole('link', { name: /^Inbox\s*4$/ })).toBeInTheDocument()
    expect(screen.getByRole('link', { name: 'Runs' })).toHaveTextContent(/^Runs$/)
  })

  it('has one Capabilities item over Connections, Plugins, Skills and Knowledge, marked current on each of their pages', async () => {
    for (const activeNav of ['plugins', 'skills', 'knowledge', 'connections'] as const) {
      const { unmount } = renderSidebar({ activeNav })
      const capabilities = screen.getByRole('link', { name: 'Capabilities' })
      expect(capabilities).toHaveAttribute('href', capabilitiesPath)
      expect(capabilities).toHaveAttribute('aria-current', 'page')
      for (const gone of ['Plugins', 'Skills', 'Knowledge', 'Connections']) expect(screen.queryByRole('link', { name: gone })).not.toBeInTheDocument()
      await screen.findByRole('link', { name: /Maps leads to WhatsApp/ })
      unmount()
    }
  })

  it('is not current on the other pages', async () => {
    renderSidebar({ activeNav: 'home' })
    expect(screen.getByRole('link', { name: 'Capabilities' })).not.toHaveAttribute('aria-current')
    await screen.findByRole('link', { name: /Maps leads to WhatsApp/ })
  })

  it('counts plugin updates on Capabilities without changing the link name', async () => {
    renderSidebar({ activeNav: 'home' })
    const badge = await screen.findByTestId('plugin-update-badge')
    expect(badge).toHaveTextContent('1')
    expect(badge).toHaveAttribute('title', '1 plugin update available')
    expect(screen.getByRole('link', { name: 'Capabilities' })).toContainElement(badge)
  })

  it('shows no plugin badge when every plugin is up to date', async () => {
    setSampleInstalledPlugin('google-maps-scraper', '1.1.0')
    renderSidebar({ activeNav: 'home' })
    await screen.findByRole('link', { name: /Maps leads to WhatsApp/ })
    expect(screen.queryByTestId('plugin-update-badge')).not.toBeInTheDocument()
  })
})
