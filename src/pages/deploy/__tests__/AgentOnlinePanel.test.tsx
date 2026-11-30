import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { useState } from 'react'
import { MemoryRouter } from 'react-router-dom'
import { getAgentDeployment } from '@/api/deploy'
import type { DeploymentView } from '@/api/deployTypes'
import { resetSampleAgents } from '@/api/sampleBackend/agents'
import { resetSampleDeploy, seedSampleDeployment, setSampleRuntimeNotices } from '@/api/sampleBackend/deploy'
import { sampleAgentId } from '@/routes'
import { AgentOnlinePanel, RunPlaceBadge } from '../AgentOnlinePanel'

function Harness({ initialView }: { initialView: DeploymentView }) {
  const [view, setView] = useState<DeploymentView | null>(initialView)
  return (
    <MemoryRouter>
      <RunPlaceBadge view={view} />
      {view ? <AgentOnlinePanel agentId={sampleAgentId} agentName="Maps leads" view={view} onViewChange={setView} /> : <p>Offline now</p>}
    </MemoryRouter>
  )
}

async function renderPanel(hasChanges = false, changes: Partial<DeploymentView['deployment']> = {}) {
  seedSampleDeployment(sampleAgentId, changes, hasChanges)
  const view = (await getAgentDeployment(sampleAgentId)) as DeploymentView
  render(<Harness initialView={view} />)
}

beforeEach(() => {
  resetSampleAgents()
  resetSampleDeploy()
})

describe('AgentOnlinePanel', () => {
  it('shows where it runs and offers to update when the agent changed', async () => {
    await renderPanel(true)
    expect(screen.getAllByText('Online · working').length).toBeGreaterThan(0)
    expect(screen.getByText('Online on Fly.io')).toBeInTheDocument()
    expect(screen.getByText('You changed this agent — update the online version?')).toBeInTheDocument()
    expect(screen.getByRole('link', { name: 'Update with latest changes' })).toHaveAttribute('href', `/agents/${sampleAgentId}/online?screen=review`)
  })

  it('offers no update when the online copy already runs the release in use', async () => {
    await renderPanel(false)
    expect(screen.getByText('Online on Fly.io')).toBeInTheDocument()
    expect(screen.queryByRole('link', { name: 'Update with latest changes' })).not.toBeInTheDocument()
    expect(screen.queryByText('You changed this agent — update the online version?')).not.toBeInTheDocument()
  })

  it('pauses, resumes and goes back to an earlier version', async () => {
    await renderPanel()
    await userEvent.click(screen.getByRole('button', { name: 'Pause' }))
    expect(await screen.findAllByText('Online · paused')).not.toHaveLength(0)
    await userEvent.click(screen.getByRole('button', { name: 'Resume' }))
    expect(await screen.findAllByText('Online · working')).not.toHaveLength(0)
    expect(await screen.findByText('Online now')).toBeInTheDocument()
    const goBack = screen.getAllByRole('button', { name: 'Go back to this' })
    expect(goBack).toHaveLength(2)
    await userEvent.click(goBack[0])
    expect(await screen.findByText(/deployed v2/)).toBeInTheDocument()
  })

  it('says nothing about the server while it runs the newest graphrt', async () => {
    await renderPanel()
    expect(screen.queryByText(/is available/)).not.toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Update' })).not.toBeInTheDocument()
  })

  it('says first what changes, then updates an older graphrt to the newest one', async () => {
    await renderPanel(false, { runtimeVersion: '0.6.4', runtimeImage: 'ghcr.io/graphrt/graphrt:0.6.4' })
    setSampleRuntimeNotices(sampleAgentId, [{ kind: 'tools_will_ask', since: '0.7.0', tools: ['telegram-bot/send_message'] }])
    expect(screen.getByText('Runs graphrt 0.6.4. Version 0.9.0 is available.')).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Update' }))
    const confirm = await screen.findByRole('dialog', { name: 'Update to graphrt 0.9.0?' })
    expect(confirm).toHaveTextContent('wait for someone')
    expect(confirm).toHaveTextContent('send_message (telegram-bot)')
    await userEvent.click(screen.getByRole('button', { name: 'Not now' }))
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()

    await userEvent.click(screen.getByRole('button', { name: 'Update' }))
    await userEvent.click(await screen.findByRole('button', { name: 'Update now' }))
    expect(await screen.findByText('Updated. It runs graphrt 0.9.0 now.')).toBeInTheDocument()
    expect(screen.queryByText(/is available/)).not.toBeInTheDocument()
    expect(await screen.findByText(/Server updated to graphrt 0.9.0/)).toBeInTheDocument()
  })

  it('offers the update when the graphrt it runs is not known', async () => {
    await renderPanel(false, { runtimeVersion: null, runtimeImage: null })
    expect(screen.getByText("We don't know which graphrt version it runs. Update to 0.9.0 to be sure.")).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Update' }))
    expect(await screen.findByText('Nothing changes in how this agent works.')).toBeInTheDocument()
  })

  it('makes a new access key from the developer details and shows it once', async () => {
    await renderPanel()
    await userEvent.click(screen.getByText('Advanced (for developers)'))
    expect(screen.getByText(/Access key: kept on this computer/)).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Make a new key' }))
    await userEvent.click(screen.getByRole('button', { name: 'Cancel' }))
    expect(screen.queryByText(/The current one stops working/)).not.toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Make a new key' }))
    await userEvent.click(screen.getByRole('button', { name: 'Make a new key' }))
    expect(await screen.findByText('grk_sample_new_key_1')).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Make a new key' })).not.toBeInTheDocument()
  })

  it('offers to remove what a failed first try left on the provider', async () => {
    seedSampleDeployment(sampleAgentId, { status: 'failed', statusMessage: 'Its online copy was created on Fly.io and its access key is saved, but it didn’t start' })
    const view = (await getAgentDeployment(sampleAgentId)) as DeploymentView
    render(<Harness initialView={view} />)
    expect(screen.getByText("It didn't go online")).toBeInTheDocument()
    expect(screen.getByText(/online copy was created on Fly.io/)).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Remove what was created on Fly.io' }))
    expect(await screen.findByText('Offline now')).toBeInTheDocument()
  })

  it('takes it offline only after the name is typed', async () => {
    await renderPanel()
    await userEvent.click(screen.getByRole('button', { name: 'Take offline' }))
    const confirm = screen.getAllByRole('button', { name: 'Take offline' }).at(-1) as HTMLElement
    expect(confirm).toBeDisabled()
    await userEvent.type(screen.getByLabelText("Type the agent's name to confirm"), 'Maps leads')
    await userEvent.click(confirm)
    expect(await screen.findByText('Offline now')).toBeInTheDocument()
    expect(screen.getByText('On this computer')).toBeInTheDocument()
  })
})
