import { render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { MemoryRouter, Route, Routes } from 'react-router-dom'
import { resetSampleAgents } from '@/api/sampleBackend/agents'
import { resetSampleRecordings } from '@/api/sampleBackend/recordings'
import { resetSampleRuns } from '@/api/sampleBackend/runs'
import { sampleCostBackend } from '@/api/sampleBackend/cost'
import { sampleHealBackend } from '@/api/sampleBackend/heal'
import { CostEstimateCard } from './CostEstimateCard'
import { RunToolsCards } from './RunToolsCards'

function renderTools(runId: string, agentId: string, status: 'done' | 'failed') {
  render(
    <MemoryRouter initialEntries={['/start']}>
      <Routes>
        <Route path="/start" element={<RunToolsCards runId={runId} agentId={agentId} status={status} failureMessage="boom" />} />
        <Route path="/runs/review" element={<p>review of the new run</p>} />
      </Routes>
    </MemoryRouter>,
  )
}

describe('RunToolsCards', () => {
  beforeEach(() => {
    resetSampleAgents()
    resetSampleRuns()
    resetSampleRecordings()
  })
  afterEach(() => vi.restoreAllMocks())

  it('plays a recorded run again for free and opens the new run', async () => {
    renderTools('maps-leads-0900', 'maps-leads', 'done')
    expect(await screen.findByText(/Playing it again calls no AI model, so it costs nothing/)).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Play it again, free' }))
    expect(await screen.findByText('review of the new run')).toBeInTheDocument()
  })

  it('compares with another recorded run and says what differs', async () => {
    renderTools('maps-leads-0900', 'maps-leads', 'done')
    await screen.findByText('Compare with another run')
    await userEvent.click(screen.getByRole('combobox', { name: 'Compare with' }))
    await userEvent.click(within(await screen.findByRole('listbox')).getAllByRole('option')[0])
    await userEvent.click(screen.getByRole('button', { name: 'Compare' }))
    expect(await screen.findByText('1 step is different.')).toBeInTheDocument()
    expect(screen.getByText('Halo Warung Bu Sari, kami bantu catering Anda.')).toBeInTheDocument()
  })

  it('offers a run without a recording to run again with one', async () => {
    renderTools('morning-digest-0700', 'morning-digest', 'done')
    expect(await screen.findByText(/This run was not recorded/)).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Run again and keep a recording' })).toBeInTheDocument()
    expect(screen.queryByText('Could a cheaper AI model do the same job?')).not.toBeInTheDocument()
  })

  it('asks before it spends on a cheaper model, then changes the agent only after a second yes', async () => {
    const apply = vi.spyOn(sampleCostBackend, 'applyModelChanges')
    const tryModels = vi.spyOn(sampleCostBackend, 'tryCheaperModels')
    renderTools('maps-leads-0900', 'maps-leads', 'done')
    await userEvent.click(await screen.findByRole('button', { name: 'See which cheaper models to try' }))
    expect(await screen.findByText('gpt-4o-mini: could save about Rp 330 per run')).toBeInTheDocument()
    expect(screen.getByText(/gpt-5.4-nano. Left out: over the limit of the test/)).toBeInTheDocument()

    await userEvent.click(screen.getByRole('button', { name: 'Try them on this run' }))
    const spend = await screen.findByRole('dialog', { name: 'Try cheaper models?' })
    expect(within(spend).getByText(/gpt-4o-mini, gpt-5.4-mini for real/)).toBeInTheDocument()
    expect(within(spend).getByText(/at most Rp 40/)).toBeInTheDocument()
    expect(tryModels).not.toHaveBeenCalled()
    await userEvent.click(within(spend).getByRole('button', { name: 'Yes, try them' }))

    expect(await screen.findByText('Move “write_message” from gpt-5.4 to gpt-4o-mini')).toBeInTheDocument()
    expect(screen.getByText('Keep “search_summary” on gpt-5.4')).toBeInTheDocument()
    expect(tryModels).toHaveBeenCalledWith('maps-leads-0900', ['gpt-4o-mini', 'gpt-5.4-mini'])
    await userEvent.click(screen.getByRole('button', { name: 'Use this model' }))
    expect(apply).not.toHaveBeenCalled()
    await userEvent.click(within(await screen.findByRole('dialog', { name: 'Change the agent?' })).getByRole('button', { name: 'Change the agent' }))
    expect(await screen.findByText(/The agent now uses the cheaper model/)).toBeInTheDocument()
    expect(apply).toHaveBeenCalledWith('maps-leads', [{ step: 'write_message', provider: 'openai', model: 'gpt-4o-mini' }])
  })

  it('shows a proved fix of a failed run as a diff and saves it only when approved', async () => {
    const reject = vi.spyOn(sampleHealBackend, 'rejectRunFix')
    const approve = vi.spyOn(sampleHealBackend, 'applyRunFix')
    renderTools('morning-digest-yesterday', 'morning-digest', 'failed')
    await userEvent.click(await screen.findByRole('button', { name: 'Look for a fix' }))
    expect(await screen.findByText('A proposed fix')).toBeInTheDocument()
    expect(screen.getByLabelText('The change')).toHaveTextContent('+ return { count: emails.length };')
    expect(screen.getByText(/This failed run now finishes/)).toBeInTheDocument()
    expect(screen.getByText(/An earlier good run still finishes/)).toBeInTheDocument()
    expect(approve).not.toHaveBeenCalled()
    await userEvent.click(screen.getByRole('button', { name: 'Approve the fix' }))
    expect(await screen.findByText(/The agent has the fix as its new version/)).toBeInTheDocument()
    expect(approve).toHaveBeenCalledWith('sample-proposal')
    expect(reject).not.toHaveBeenCalled()
  })

  it('says nothing was changed when the fix is refused', async () => {
    const reject = vi.spyOn(sampleHealBackend, 'rejectRunFix')
    renderTools('morning-digest-yesterday', 'morning-digest', 'failed')
    await userEvent.click(await screen.findByRole('button', { name: 'Look for a fix' }))
    await userEvent.click(await screen.findByRole('button', { name: 'No thanks' }))
    expect(await screen.findByText('Nothing was changed.')).toBeInTheDocument()
    await waitFor(() => expect(reject).toHaveBeenCalledWith('sample-proposal'))
  })

  it('shows the failure and asks for a recording first when a failed run has none', async () => {
    renderTools('some-failed-run', 'morning-digest', 'failed')
    expect(await screen.findByText('boom')).toBeInTheDocument()
    expect(screen.getByText(/Graphrt needs to see the failure again/)).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Look for a fix' })).not.toBeInTheDocument()
  })
})

describe('CostEstimateCard', () => {
  beforeEach(() => resetSampleRecordings())

  it('asks the prices only when asked, and says what the figure is based on', async () => {
    const estimate = vi.spyOn(sampleCostBackend, 'estimateAgentCost')
    render(<CostEstimateCard agentId="maps-leads" />)
    expect(estimate).not.toHaveBeenCalled()
    await userEvent.click(screen.getByRole('button', { name: 'Estimate the cost' }))
    expect(await screen.findByText('About Rp 420 per run')).toBeInTheDocument()
    expect(screen.getByText('Between Rp 280 – Rp 640')).toBeInTheDocument()
    expect(screen.getByText('Based on what a recorded run really used.')).toBeInTheDocument()
    expect(estimate).toHaveBeenCalledWith('maps-leads', 'maps-leads-0900')
  })

  it('falls back to a rough guess for an agent without a recorded run', async () => {
    render(<CostEstimateCard agentId="catering-assistant" />)
    await userEvent.click(screen.getByRole('button', { name: 'Estimate the cost' }))
    expect(await screen.findByText(/A rough guess from the agent’s instructions/)).toBeInTheDocument()
  })
})
