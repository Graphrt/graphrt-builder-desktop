import { render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { MemoryRouter, Route, Routes } from 'react-router-dom'
import { resetSampleAgents } from '@/api/sampleBackend/agents'
import { resetSampleRecordings } from '@/api/sampleBackend/recordings'
import { resetSampleRuns } from '@/api/sampleBackend/runs'
import { sampleCostBackend } from '@/api/sampleBackend/cost'
import { sampleHealBackend } from '@/api/sampleBackend/heal'
import type { SavingsPlan } from '@/api/costTypes'
import { setLocale } from '@/i18n'
import { CostEstimateCard, CostEstimateView } from './CostEstimateCard'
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
    expect(within(spend).getByText(/run this recorded run again on gpt-4o-mini, gpt-5.4-mini, once for each model/)).toBeInTheDocument()
    expect(within(spend).getByText(/The instructions and the data of the run go to OpenAI for this/)).toBeInTheDocument()
    expect(within(spend).getByText(/Steps that send or save can run for real again, for example an email or a message\. Helper agents always run for real, with their own AI provider/)).toBeInTheDocument()
    expect(within(spend).getByText(/It uses your AI credit, key or account\. By our estimate it costs about Rp 40 at most, not counting other agents it uses/)).toBeInTheDocument()
    expect(within(spend).getByText(/the token counts or the size of the call when there are none/)).toBeInTheDocument()
    expect(within(spend).getByText(/When the agent stops to ask you, the test of that model ends/)).toBeInTheDocument()
    expect(screen.getByText(/By our estimate, trying them costs about .* not counting other agents this agent uses/)).toBeInTheDocument()
    expect(within(spend).getByText(/these parts are sent to Graphrt to compare them\. The AI answers of this run and the new ones/)).toBeInTheDocument()
    expect(within(spend).getByText('The instructions, your files and what the tools answered are not sent for this comparison.')).toBeInTheDocument()
    expect(tryModels).not.toHaveBeenCalled()
    await userEvent.click(within(spend).getByRole('button', { name: 'I agree, try them' }))

    expect(await screen.findByText('Move “write_message” from gpt-5.4 to gpt-4o-mini')).toBeInTheDocument()
    expect(screen.getByText('Keep “search_summary” on gpt-5.4')).toBeInTheDocument()
    expect(tryModels).toHaveBeenCalledWith('maps-leads-0900', ['gpt-4o-mini', 'gpt-5.4-mini'], true)
    await userEvent.click(screen.getByRole('button', { name: 'Use this model' }))
    expect(apply).not.toHaveBeenCalled()
    await userEvent.click(within(await screen.findByRole('dialog', { name: 'Change the agent?' })).getByRole('button', { name: 'Change the agent' }))
    expect(await screen.findByText(/The agent now uses the cheaper model/)).toBeInTheDocument()
    expect(apply).toHaveBeenCalledWith('maps-leads', [{ step: 'write_message', provider: 'openai', model: 'gpt-4o-mini' }])
  })

  it('says what finding the models sends before the click, and cancelling the question sends and runs nothing', async () => {
    const tryModels = vi.spyOn(sampleCostBackend, 'tryCheaperModels')
    renderTools('maps-leads-0900', 'maps-leads', 'done')
    expect(await screen.findByText(/To find the models, only model names and the size of each call are sent to Graphrt\. Before any text of the run is sent, you are told what is sent and to whom, and you decide\./)).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'See which cheaper models to try' }))
    await userEvent.click(await screen.findByRole('button', { name: 'Try them on this run' }))
    const spend = await screen.findByRole('dialog', { name: 'Try cheaper models?' })
    await userEvent.click(within(spend).getByRole('button', { name: 'Cancel' }))
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    expect(tryModels).not.toHaveBeenCalled()
  })

  it('names Graphrt Credit as the receiver of the instructions for a run on Graphrt Credit, also in Indonesian', async () => {
    const plan = await sampleCostBackend.getSavingsPlan('maps-leads-0900')
    vi.spyOn(sampleCostBackend, 'getSavingsPlan').mockResolvedValue({ ...plan, provider: 'graphrt' } satisfies SavingsPlan)
    setLocale('id')
    try {
      renderTools('maps-leads-0900', 'maps-leads', 'done')
      await userEvent.click(await screen.findByRole('button', { name: 'Lihat model murah yang bisa dicoba' }))
      await userEvent.click(await screen.findByRole('button', { name: 'Coba pada run ini' }))
      const spend = await screen.findByRole('dialog', { name: 'Coba model yang lebih murah?' })
      expect(within(spend).getByText(/Untuk itu petunjuk dan data run ini dikirim ke Graphrt Credit/)).toBeInTheDocument()
      expect(within(spend).getByText(/Agent pembantu selalu berjalan sungguhan/)).toBeInTheDocument()
      expect(within(spend).getByText('Petunjuk, file kamu, dan jawaban dari alat tidak dikirim untuk perbandingan ini.')).toBeInTheDocument()
      expect(within(spend).getByRole('button', { name: 'Saya setuju, coba' })).toBeInTheDocument()
    } finally {
      setLocale('en')
    }
  })

  it('keeps the button off while a test runs, so a second question or test cannot start', async () => {
    let finish: (advice: Awaited<ReturnType<typeof sampleCostBackend.tryCheaperModels>>) => void = () => {}
    const tryModels = vi.spyOn(sampleCostBackend, 'tryCheaperModels').mockImplementation(() => new Promise((resolve) => (finish = resolve)))
    renderTools('maps-leads-0900', 'maps-leads', 'done')
    await userEvent.click(await screen.findByRole('button', { name: 'See which cheaper models to try' }))
    await userEvent.click(await screen.findByRole('button', { name: 'Try them on this run' }))
    await userEvent.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'I agree, try them' }))
    expect(await screen.findByText('Trying the cheaper models…')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Try them on this run' })).toBeDisabled()
    await userEvent.click(screen.getByRole('button', { name: 'Try them on this run' }))
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    expect(tryModels).toHaveBeenCalledTimes(1)
    finish({ runId: 'maps-leads-0900', provider: 'openai', tried: [], leftOut: [], steps: [], savesPerRun: 0 })
    await waitFor(() => expect(screen.queryByText('Trying the cheaper models…')).not.toBeInTheDocument())
  })

  it('names an AI command line tool with the AI service behind it, not as on this computer', async () => {
    const plan = await sampleCostBackend.getSavingsPlan('maps-leads-0900')
    vi.spyOn(sampleCostBackend, 'getSavingsPlan').mockResolvedValue({ ...plan, provider: 'claude-code-cli' } satisfies SavingsPlan)
    renderTools('maps-leads-0900', 'maps-leads', 'done')
    await userEvent.click(await screen.findByRole('button', { name: 'See which cheaper models to try' }))
    await userEvent.click(await screen.findByRole('button', { name: 'Try them on this run' }))
    const spend = await screen.findByRole('dialog', { name: 'Try cheaper models?' })
    expect(within(spend).getByText(/The instructions and the data of the run go to Claude Code and the AI service behind it for this/)).toBeInTheDocument()
    expect(within(spend).queryByText(/on this computer/)).not.toBeInTheDocument()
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

  it('shows two calls of one step as two rows without a React key warning', () => {
    const consoleError = vi.spyOn(console, 'error')
    const cost = { low: 1, expected: 2, high: 3 }
    render(
      <CostEstimateView
        estimate={{ fromRecording: true, total: cost, notPriced: [], noModelSteps: false, steps: [{ step: 'write', model: 'gpt-4o-mini', calls: 1, cost }, { step: 'write', model: 'gpt-4o-mini', calls: 1, cost }] }}
      />,
    )
    expect(screen.getAllByText('write · gpt-4o-mini')).toHaveLength(2)
    expect(consoleError).not.toHaveBeenCalled()
  })

  it('says what is sent before the click, in both languages', () => {
    const english = render(<CostEstimateCard agentId="maps-leads" />)
    expect(screen.getByText('From this agent, only the names of the AI models and the size of each call (tokens or characters) are sent to Graphrt. Instructions, answers and files are not sent for this.')).toBeInTheDocument()
    english.unmount()
    setLocale('id')
    try {
      render(<CostEstimateCard agentId="morning-digest" />)
      expect(screen.getByText('Dari agent ini, yang dikirim ke Graphrt hanya nama model AI dan ukuran tiap panggilan (token atau karakter). Petunjuk, jawaban, dan file tidak dikirim untuk ini.')).toBeInTheDocument()
    } finally {
      setLocale('en')
    }
  })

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
