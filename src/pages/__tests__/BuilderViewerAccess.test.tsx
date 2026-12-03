import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { MemoryRouter, Route, Routes } from 'react-router-dom'
import type { AgentCollab } from '@/api/collabTypes'
import { resetSampleAgents } from '@/api/sampleBackend/agents'
import { resetSampleBuilder } from '@/api/sampleBackend/builder'
import { resetSampleCredentials } from '@/api/sampleBackend/credentials'
import { resetSamplePlugins, setSampleAgentPluginNeeds } from '@/api/sampleBackend/plugins'
import { resetCanChangeForTests } from '@/hooks/useCanChange'
import { agentPath, agentRoutePatterns } from '@/routes'
import { installReactFlowTestEnvironment } from '@/test/reactFlowTestEnvironment'
import { BuilderPage } from '../BuilderPage'

vi.mock('../agent-builder/nodes/flow/layoutEngine', () => import('../agent-builder/nodes/__tests__/fakeElkLayout'))

// What the team server says about the signed-in person for this agent; tests change it and "tell" the page.
let collab: AgentCollab = { shared: true, link: null, connection: 'connected', role: 'viewer', readOnly: true, people: [], message: null }
const agentCollabListeners = new Set<(agentId: string) => void>()
vi.mock('@/api/collab', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/api/collab')>()),
  getAgentCollab: async () => collab,
  onAgentCollabChanged: async (onChange: (agentId: string) => void) => {
    agentCollabListeners.add(onChange)
    return () => void agentCollabListeners.delete(onChange)
  },
}))

function renderBuilder() {
  return render(
    <MemoryRouter initialEntries={[agentPath('builder', 'maps-leads')]}>
      <Routes>
        <Route path={agentRoutePatterns.builder} element={<BuilderPage />} />
      </Routes>
    </MemoryRouter>,
  )
}

describe('Builder page for someone who may only look', () => {
  beforeAll(() => installReactFlowTestEnvironment())
  beforeEach(() => {
    resetSampleAgents()
    resetSampleBuilder()
    resetSampleCredentials()
    resetSamplePlugins()
    resetCanChangeForTests()
    agentCollabListeners.clear()
    collab = { shared: true, link: null, connection: 'connected', role: 'viewer', readOnly: true, people: [], message: null }
  })

  it('turns off everything that changes the agent, says why, and keeps reading and Try it', async () => {
    setSampleAgentPluginNeeds('maps-leads', [])
    renderBuilder()
    await screen.findByRole('heading', { name: 'Maps leads to WhatsApp' })
    const prompt = await screen.findByLabelText('Describe a change', { selector: 'textarea' })
    await waitFor(() => expect(prompt).toBeDisabled())
    expect(screen.getByRole('button', { name: 'Send' })).toBeDisabled()
    expect(screen.getByRole('button', { name: 'Delete agent' })).toBeDisabled()
    expect(screen.queryByTitle('Rename')).not.toBeInTheDocument()
    expect(screen.getByRole('link', { name: 'Put it online' })).toHaveAttribute('aria-disabled', 'true')
    expect(screen.getAllByRole('note').some((note) => /only people with change access/i.test(note.textContent ?? ''))).toBe(true)
    // Reading and trying stay on.
    expect(await screen.findByRole('link', { name: /Test with 1 place|Test this agent/ })).toBeEnabled()
    expect(screen.getByRole('link', { name: 'Test & release' })).not.toHaveAttribute('aria-disabled')
    expect(screen.getByRole('tab', { name: 'Runs' })).toBeEnabled()
    const abilities = await screen.findAllByRole('button', { name: /^Change:/ })
    for (const button of abilities) expect(button).toHaveAttribute('aria-disabled', 'true')
  })

  it('leaves the Nodes canvas read-only', async () => {
    renderBuilder()
    fireEvent.click(await screen.findByRole('tab', { name: 'Nodes' }))
    const canvas = await screen.findByTestId('node-canvas')
    await waitFor(() => expect(within(canvas).getByTestId('node-search_maps')).toBeInTheDocument())
    expect(within(canvas).getByTestId('node-search_maps')).toBeInTheDocument()
    // Nodes cannot be dragged or connected: the canvas is in its read-only state.
    expect(canvas.querySelector('.react-flow__node-draggable, .draggable')).toBeNull()
  })

  it('takes the new role as soon as the server says the sharing changed', async () => {
    renderBuilder()
    const prompt = await screen.findByLabelText('Describe a change', { selector: 'textarea' })
    await waitFor(() => expect(prompt).toBeDisabled())
    collab = { ...collab, role: 'operator', readOnly: false }
    await act(async () => {
      for (const listener of [...agentCollabListeners]) listener('maps-leads')
      await new Promise((resolve) => setTimeout(resolve, 20))
    })
    await waitFor(() => expect(screen.getByLabelText('Describe a change', { selector: 'textarea' })).toBeEnabled())
    expect(screen.getByRole('button', { name: 'Delete agent' })).toBeEnabled()
  })

  it('changes nothing for a person who may change (the desktop owner)', async () => {
    collab = { shared: false, link: null, connection: 'local', role: null, readOnly: false, people: [], message: null }
    renderBuilder()
    await screen.findByRole('heading', { name: 'Maps leads to WhatsApp' })
    expect(screen.getByLabelText('Describe a change', { selector: 'textarea' })).toBeEnabled()
    expect(screen.getByRole('button', { name: 'Delete agent' })).toBeEnabled()
    expect(screen.getByTitle('Rename')).toBeEnabled()
    expect(screen.queryByRole('note')).not.toBeInTheDocument()
  })
})
