import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { MemoryRouter, Route, Routes } from 'react-router-dom'
import { sampleAgentGraphBackend } from '@/api/sampleBackend/agentGraph'
import { resetSampleAgents, sampleAgentsBackend } from '@/api/sampleBackend/agents'
import { resetSampleBuilder, sampleBuildTiming } from '@/api/sampleBackend/builder'
import { resetSampleCredentials } from '@/api/sampleBackend/credentials'
import { resetSamplePlugins } from '@/api/sampleBackend/plugins'
import { toGraphEdit } from '../agent-builder/nodes/graphEdits'
import { agentPath, agentRoutePatterns } from '@/routes'
import { installReactFlowTestEnvironment } from '@/test/reactFlowTestEnvironment'
import { BuilderPage } from '../BuilderPage'

vi.mock('../agent-builder/nodes/flow/layoutEngine', () => import('../agent-builder/nodes/__tests__/fakeElkLayout'))

// The team server's "someone else changed this agent" event, fired by hand.
const remoteChangeListeners = new Set<(agentId: string) => void>()
vi.mock('@/api/collab', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/api/collab')>()),
  onSharedAgentChanged: async (onChange: (agentId: string) => void) => {
    remoteChangeListeners.add(onChange)
    return () => void remoteChangeListeners.delete(onChange)
  },
}))

function fireRemoteChange(agentId: string) {
  return act(async () => {
    for (const listener of [...remoteChangeListeners]) listener(agentId)
    await new Promise((resolve) => setTimeout(resolve, 50))
  })
}

describe('Builder page when someone else changes the agent', () => {
  beforeAll(() => installReactFlowTestEnvironment())
  beforeEach(() => {
    resetSampleAgents()
    resetSampleBuilder()
    resetSampleCredentials()
    resetSamplePlugins()
    sampleBuildTiming.revisionStageDelayMs = 1
    remoteChangeListeners.clear()
  })

  function renderBuilder() {
    return render(
      <MemoryRouter initialEntries={[agentPath('builder', 'maps-leads')]}>
        <Routes>
          <Route path={agentRoutePatterns.builder} element={<BuilderPage />} />
        </Routes>
      </MemoryRouter>,
    )
  }

  it('shows the new name without a reload', async () => {
    renderBuilder()
    expect(await screen.findByRole('heading', { name: 'Maps leads to WhatsApp' })).toBeInTheDocument()
    await sampleAgentsBackend.renameAgent('maps-leads', 'Renamed by a teammate')
    await fireRemoteChange('maps-leads')
    expect(await screen.findByRole('heading', { name: 'Renamed by a teammate' })).toBeInTheDocument()
  })

  /** A teammate renames a step in their Nodes view and saves: a new version of the agent. */
  async function teammateRenamesStep(title: string) {
    const graph = await sampleAgentGraphBackend.getAgentGraph('maps-leads')
    const edit = toGraphEdit({ ...graph, nodes: graph.nodes.map((node) => (node.id === 'write_message' ? { ...node, title } : node)) }, { description: 'renamed a step' })
    const result = await sampleAgentGraphBackend.saveAgentGraph('maps-leads', graph.version, edit)
    expect(result.saved).toBe(true)
  }

  it('shows the new steps without a reload', async () => {
    renderBuilder()
    expect(await screen.findByText('Write a short message')).toBeInTheDocument()
    await teammateRenamesStep('Teammate renamed this step')
    await fireRemoteChange('maps-leads')
    expect(await screen.findByText('Teammate renamed this step')).toBeInTheDocument()
    expect(screen.queryByText('Write a short message')).not.toBeInTheDocument()
  })

  it('shows the new graph without a reload, also when the Nodes view is already open', async () => {
    renderBuilder()
    fireEvent.click(await screen.findByRole('tab', { name: 'Nodes' }))
    const canvas = await screen.findByTestId('node-canvas')
    await waitFor(() => expect(within(canvas).getByTestId('node-write_message')).toHaveTextContent('Write a short message'))
    await teammateRenamesStep('Teammate renamed this step')
    await fireRemoteChange('maps-leads')
    await waitFor(() => expect(within(canvas).getByTestId('node-write_message')).toHaveTextContent('Teammate renamed this step'))
  })

  it('ignores changes of other agents and runs one refresh at a time for a burst', async () => {
    const getAgent = vi.spyOn(sampleAgentsBackend, 'getAgent')
    renderBuilder()
    await screen.findByRole('heading', { name: 'Maps leads to WhatsApp' })
    const loads = getAgent.mock.calls.length
    await fireRemoteChange('another-agent')
    expect(getAgent.mock.calls.length).toBe(loads)
    await act(async () => {
      for (const listener of [...remoteChangeListeners]) {
        listener('maps-leads')
        listener('maps-leads')
        listener('maps-leads')
      }
      await new Promise((resolve) => setTimeout(resolve, 100))
    })
    // One refresh plus at most one queued after it, not three.
    expect(getAgent.mock.calls.length - loads).toBeLessThanOrEqual(2)
  })
})
