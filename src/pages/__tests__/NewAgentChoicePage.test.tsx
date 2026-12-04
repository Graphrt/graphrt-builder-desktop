import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { MemoryRouter, Route, Routes, useLocation } from 'react-router-dom'
import { BackendError } from '@/api/client'
import { setHostKindForTests } from '@/host'
import { resetSampleAgents, sampleAgentsBackend } from '@/api/sampleBackend/agents'
import { sampleBuilderBackend } from '@/api/sampleBackend/builder'
import { agentRoutePatterns, importProjectPath, routePaths } from '@/routes'
import { NewAgentChoicePage } from '../NewAgentChoicePage'

function BuilderStandIn() {
  const location = useLocation()
  return <p>Builder screen {location.pathname}{location.search}</p>
}

function renderChoicePage() {
  return render(
    <MemoryRouter initialEntries={[routePaths.newAgent]}>
      <Routes>
        <Route path={routePaths.newAgent} element={<NewAgentChoicePage />} />
        <Route path={routePaths.describeAgent} element={<p>Describe screen</p>} />
        <Route path={importProjectPath} element={<p>Import screen</p>} />
        <Route path={agentRoutePatterns.builder} element={<BuilderStandIn />} />
      </Routes>
    </MemoryRouter>,
  )
}

describe('NewAgentChoicePage', () => {
  beforeEach(() => resetSampleAgents())
  afterEach(() => vi.restoreAllMocks())

  it('offers import, building by hand and describing it to AI as three cards', () => {
    renderChoicePage()
    expect(screen.getByRole('heading', { level: 1, name: 'How do you want to start?' })).toBeInTheDocument()
    expect(screen.getByRole('link', { name: /Import a project/ })).toHaveAttribute('href', importProjectPath)
    expect(screen.getByRole('button', { name: /Build it yourself/ })).toBeEnabled()
    expect(screen.getByRole('link', { name: /Describe it to AI/ })).toHaveAttribute('href', routePaths.describeAgent)
  })

  it('offers the Import card in Studio too, worded for a zip or a link', () => {
    setHostKindForTests('web')
    // Studio's event stream: nothing happens on it here.
    vi.stubGlobal('EventSource', class { addEventListener() {} removeEventListener() {} close() {} })
    try {
      renderChoicePage()
      const card = screen.getByRole('link', { name: /Import a project/ })
      expect(card).toHaveAttribute('href', importProjectPath)
      expect(card).toHaveTextContent('as a zip file or a public GitHub link')
      expect(card).toHaveTextContent('Upload a zip or paste a link')
      expect(card).not.toHaveTextContent('folder')
    } finally {
      setHostKindForTests(null)
      vi.unstubAllGlobals()
    }
  })

  it('opens the existing project import from the Import card', () => {
    renderChoicePage()
    fireEvent.click(screen.getByRole('link', { name: /Import a project/ }))
    expect(screen.getByText('Import screen')).toBeInTheDocument()
  })

  it('opens the describe screen from the AI card', () => {
    renderChoicePage()
    fireEvent.click(screen.getByRole('link', { name: /Describe it to AI/ }))
    expect(screen.getByText('Describe screen')).toBeInTheDocument()
  })

  it('builds by hand: makes a blank agent and opens its Nodes tab without calling a model', async () => {
    const buildAgent = vi.spyOn(sampleBuilderBackend, 'buildAgent')
    const reviseAgent = vi.spyOn(sampleBuilderBackend, 'reviseAgent')
    renderChoicePage()
    fireEvent.click(screen.getByRole('button', { name: /Build it yourself/ }))
    const builder = await screen.findByText(/^Builder screen \/agents\/.+\/steps\?tab=nodes$/)
    expect(builder).toBeInTheDocument()
    const created = (await sampleAgentsBackend.listAgents()).filter((agent) => agent.name === 'New agent')
    expect(created).toHaveLength(1)
    expect(created[0]).toMatchObject({ kind: 'task', status: 'draft', currentVersion: 1 })
    expect(buildAgent).not.toHaveBeenCalled()
    expect(reviseAgent).not.toHaveBeenCalled()
  })

  it('shows the reason and stays on the page when the agent could not be created', async () => {
    vi.spyOn(sampleAgentsBackend, 'createBlankAgent').mockRejectedValue(new BackendError('invalid_input', 'disk is full'))
    renderChoicePage()
    fireEvent.click(screen.getByRole('button', { name: /Build it yourself/ }))
    expect(await screen.findByRole('alert')).toHaveTextContent('Could not create the agent')
    expect(screen.getByRole('alert')).toHaveTextContent('disk is full')
    await waitFor(() => expect(screen.getByRole('button', { name: /Build it yourself/ })).toBeEnabled())
  })
})
