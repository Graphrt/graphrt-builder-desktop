import { fireEvent, render, screen, within } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import type { Agent } from '@/api/types'
import { BackendError } from '@/api/client'
import { resetSampleAgents, sampleAgentsBackend } from '@/api/sampleBackend/agents'
import { resetSamplePlugins, setSampleInstalledPlugin } from '@/api/sampleBackend/plugins'
import { agentPath, capabilitiesPath, chatbotSetupPath, routePaths } from '@/routes'
import { Sidebar } from './Sidebar'

function renderSidebar(props: Parameters<typeof Sidebar>[0]) {
  return render(
    <MemoryRouter>
      <Sidebar {...props} />
    </MemoryRouter>,
  )
}

/** Example agents, newest first: each one a minute older than the one before. */
function exampleAgents(names: string[]): Agent[] {
  return names.map((name, index) => ({
    id: `agent-${index}`,
    name,
    kind: 'task',
    description: '',
    flowYaml: '',
    status: index % 3 === 0 ? 'active' : 'draft',
    currentVersion: 1,
    createdAt: '2026-12-01T00:00:00Z',
    updatedAt: new Date(Date.now() - (index + 1) * 60_000).toISOString(),
  }))
}

/** 25 agents: two groups of copies (9 and 4) and 12 single agents. */
const twentyFiveAgents = exampleAgents([
  'Morning email digest',
  'blog-writer',
  'blog-writer-v8-old',
  'Support bot',
  'blog-writer-v7-old',
  'blog-research',
  'blog-writer-v6-old',
  'Invoice reminders',
  'blog-writer-v5-old',
  'blog-research-v2-old',
  'blog-writer-v4-old',
  'Lead scoring',
  'blog-writer-v3-old',
  'blog-research-old',
  'blog-writer-v2-old',
  'Weekly sales recap for the regional team in Jakarta and Bandung',
  'blog-writer-old',
  'blog-research-v1-old',
  'Order intake',
  'Stock alerts',
  'Review replies',
  'Shift planner',
  'Expense checker',
  'Newsletter',
  'Daily standup notes',
])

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

  it('keeps New agent at its full height however long the list is', async () => {
    vi.spyOn(sampleAgentsBackend, 'listAgents').mockResolvedValue(twentyFiveAgents)
    renderSidebar({})
    await screen.findByRole('link', { name: /Support bot/ })
    const newAgent = screen.getByRole('link', { name: 'New agent' })
    expect(newAgent).toHaveClass('h-9', 'shrink-0')
  })

  it('lists agents newest change first, each with its status for screen readers', async () => {
    vi.spyOn(sampleAgentsBackend, 'listAgents').mockResolvedValue([...exampleAgents(['Newest', 'Middle', 'Oldest'])].reverse())
    renderSidebar({})
    await screen.findByRole('link', { name: /Newest/ })
    const names = screen.getAllByRole('link').map((link) => link.getAttribute('title')).filter((title) => ['Newest', 'Middle', 'Oldest'].includes(title ?? ''))
    expect(names).toEqual(['Newest', 'Middle', 'Oldest'])
    expect(screen.getByRole('link', { name: /Newest, Active/ })).toBeInTheDocument()
    expect(screen.getByRole('link', { name: /Middle, Draft/ })).toBeInTheDocument()
    // Running is a filled dot, ready but not running a hollow ring: not told apart by colour alone.
    const dotOf = (name: string) => screen.getByRole('link', { name: new RegExp(name) }).querySelector('[data-tone]')
    expect(dotOf('Newest')).toHaveAttribute('data-tone', 'ok')
    expect(dotOf('Newest')).toHaveClass('bg-ok')
    expect(dotOf('Middle')).toHaveAttribute('data-tone', 'brand')
    expect(dotOf('Middle')).toHaveClass('bg-transparent', 'border-teal')
    expect(screen.queryByRole('searchbox')).not.toBeInTheDocument()
  })

  it('folds copies of one agent into a group that opens onto what sets each copy apart', async () => {
    vi.spyOn(sampleAgentsBackend, 'listAgents').mockResolvedValue(twentyFiveAgents)
    renderSidebar({})
    const writer = await screen.findByRole('button', { name: 'blog-writer, 9 agents' })
    expect(screen.getByRole('button', { name: 'blog-research, 4 agents' })).toHaveAttribute('aria-expanded', 'false')
    expect(writer).toHaveAttribute('aria-expanded', 'false')
    expect(screen.queryByRole('link', { name: /blog-writer-v8-old/ })).not.toBeInTheDocument()
    fireEvent.click(writer)
    expect(writer).toHaveAttribute('aria-expanded', 'true')
    const copy = screen.getByRole('link', { name: /blog-writer-v8-old/ })
    expect(copy).toHaveTextContent('v8-old')
    expect(copy).toHaveAttribute('title', 'blog-writer-v8-old')
    expect(screen.getByRole('link', { name: /^blog-writer,/ })).toHaveTextContent('Main')
    // Agents that only start alike stay apart.
    expect(screen.getByText('Support bot')).toBeInTheDocument()
  })

  it('opens the group of the agent that is open', async () => {
    vi.spyOn(sampleAgentsBackend, 'listAgents').mockResolvedValue(twentyFiveAgents)
    const active = twentyFiveAgents.find((agent) => agent.name === 'blog-research-v2-old')
    renderSidebar({ agents: { kind: 'list', activeAgentId: active?.id } })
    expect(await screen.findByRole('button', { name: 'blog-research, 4 agents' })).toHaveAttribute('aria-expanded', 'true')
    expect(screen.getByRole('link', { name: /blog-research-v2-old/ })).toHaveAttribute('aria-current', 'page')
    expect(screen.getByRole('button', { name: 'blog-writer, 9 agents' })).toHaveAttribute('aria-expanded', 'false')
  })

  it('searches full names, inside groups too, and Escape empties the search', async () => {
    vi.spyOn(sampleAgentsBackend, 'listAgents').mockResolvedValue(twentyFiveAgents)
    renderSidebar({})
    const search = await screen.findByRole('searchbox', { name: 'Find an agent' })
    fireEvent.change(search, { target: { value: 'V7' } })
    expect(screen.getByRole('link', { name: /blog-writer-v7-old/ })).toBeInTheDocument()
    expect(screen.queryByRole('link', { name: /Support bot/ })).not.toBeInTheDocument()
    fireEvent.change(search, { target: { value: 'payroll' } })
    expect(screen.getByText('No agent matches “payroll”')).toBeInTheDocument()
    fireEvent.keyDown(search, { key: 'Escape' })
    expect(search).toHaveValue('')
    expect(screen.getByRole('link', { name: /Support bot/ })).toBeInTheDocument()
  })

  it('shows 30 rows, then a link to every agent', async () => {
    const many = exampleAgents(Array.from({ length: 34 }, (_, index) => `Agent number ${String.fromCharCode(65 + (index % 26))}${Math.floor(index / 26)}x`))
    vi.spyOn(sampleAgentsBackend, 'listAgents').mockResolvedValue(many)
    renderSidebar({})
    const seeAll = await screen.findByRole('link', { name: 'See all 34 agents' })
    expect(seeAll).toHaveAttribute('href', routePaths.home)
    const list = seeAll.parentElement as HTMLElement
    expect(within(list).getAllByRole('listitem')).toHaveLength(30)
  })
})
