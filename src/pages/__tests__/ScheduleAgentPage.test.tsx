import { fireEvent, render, screen } from '@testing-library/react'
import { MemoryRouter, Route, Routes } from 'react-router-dom'
import { BackendError } from '@/api/client'
import { resetSampleTriggers, sampleTriggersBackend } from '@/api/sampleBackend/triggers'
import { agentRoutePatterns, routePaths } from '@/routes'
import { ScheduleAgentPage } from '@/pages/ScheduleAgentPage'

function renderScheduleAgentPage(agentId = 'maps-leads') {
  return render(
    <MemoryRouter initialEntries={[`/agents/${agentId}/schedule`]}>
      <Routes>
        <Route path={agentRoutePatterns.scheduleAgent} element={<ScheduleAgentPage />} />
        <Route path={routePaths.home} element={<p>Home screen</p>} />
        <Route path={routePaths.runResult} element={<p>Run result screen</p>} />
      </Routes>
    </MemoryRouter>,
  )
}

describe('ScheduleAgentPage', () => {
  beforeEach(() => {
    resetSampleTriggers()
  })

  afterEach(() => {
    vi.restoreAllMocks()
  })

  it('opens as a dialog named after the agent, with the schedule it already has', async () => {
    renderScheduleAgentPage()
    expect(await screen.findByLabelText('Time')).toHaveValue('09:00')
    expect(screen.getByRole('dialog', { name: 'Run it on a schedule' })).toBeInTheDocument()
    expect(screen.getByText('Maps leads to WhatsApp')).toBeInTheDocument()
    expect(screen.getByRole('radio', { name: 'Weekdays' })).toBeChecked()
  })

  it('opens with the stored time and days of an agent scheduled every day', async () => {
    renderScheduleAgentPage('morning-digest')
    expect(await screen.findByText('Morning email digest')).toBeInTheDocument()
    expect(screen.getByRole('radio', { name: 'Every day' })).toBeChecked()
    expect(screen.getByLabelText('Time')).toHaveValue('07:00')
  })

  it('opens an agent that was never scheduled with the default time', async () => {
    renderScheduleAgentPage('leads-recap')
    expect(await screen.findByText('Leads to sales recap')).toBeInTheDocument()
    expect(screen.getByRole('radio', { name: 'Weekdays' })).toBeChecked()
    expect(screen.getByLabelText('Time')).toHaveValue('09:00')
  })

  it('shows the agent\'s own inputs and nothing from another agent', async () => {
    renderScheduleAgentPage('catering-assistant')
    expect(await screen.findByLabelText('Customer message')).toBeInTheDocument()
    expect(screen.queryByLabelText('City')).not.toBeInTheDocument()
    expect(screen.queryByText('Skip places I already messaged')).not.toBeInTheDocument()
    expect(screen.queryByText('Maps leads to WhatsApp')).not.toBeInTheDocument()
  })

  it('hides the inputs while running by hand', async () => {
    renderScheduleAgentPage('catering-assistant')
    await screen.findByLabelText('Customer message')
    fireEvent.click(screen.getByRole('radio', { name: 'By hand' }))
    expect(screen.queryByLabelText('Customer message')).not.toBeInTheDocument()
  })

  it('asks for nothing each run when the agent has no inputs', async () => {
    renderScheduleAgentPage('leads-recap')
    await screen.findByText('Leads to sales recap')
    expect(screen.queryByText('Each run')).not.toBeInTheDocument()
  })

  it('previews the next runs of the chosen schedule', async () => {
    const previewSpy = vi.spyOn(sampleTriggersBackend, 'previewSchedule')
    renderScheduleAgentPage()
    await screen.findByLabelText('Time')
    expect(await screen.findByText(/^Next runs: (Mon|Tue|Wed|Thu|Fri) \d+ \w+ 09:00/)).toBeInTheDocument()
    expect(previewSpy).toHaveBeenCalledWith('0 0 9 * * Mon-Fri', 'Asia/Jakarta', 3)
    fireEvent.click(screen.getByRole('radio', { name: 'Every day' }))
    fireEvent.change(screen.getByLabelText('Time'), { target: { value: '07:30' } })
    expect(previewSpy).toHaveBeenLastCalledWith('0 30 7 * * *', 'Asia/Jakarta', 3)
    expect(await screen.findByText(/07:30 · .* 07:30 · .* 07:30$/)).toBeInTheDocument()
  })

  it('builds a custom schedule from the chosen days', async () => {
    const previewSpy = vi.spyOn(sampleTriggersBackend, 'previewSchedule')
    renderScheduleAgentPage('leads-recap')
    await screen.findByText('Leads to sales recap')
    fireEvent.click(screen.getByRole('radio', { name: 'Custom' }))
    fireEvent.click(screen.getByRole('button', { name: 'Wed' }))
    expect(previewSpy).toHaveBeenLastCalledWith('0 0 9 * * Mon,Fri', 'Asia/Jakarta', 3)
    fireEvent.click(screen.getByRole('button', { name: 'Mon' }))
    fireEvent.click(screen.getByRole('button', { name: 'Fri' }))
    expect(await screen.findByText('Pick a time and at least one day')).toBeInTheDocument()
  })

  it('disables the time fields when running by hand', async () => {
    renderScheduleAgentPage()
    await screen.findByLabelText('Time')
    fireEvent.click(screen.getByRole('radio', { name: 'By hand' }))
    expect(screen.getByRole('radio', { name: 'By hand' })).toBeChecked()
    expect(screen.getByLabelText('Time')).toBeDisabled()
    expect(screen.getByLabelText('Time zone')).toBeDisabled()
    expect(screen.getByText('Runs only when you start it')).toBeInTheDocument()
  })

  it('updates the stored trigger with the agent\'s own inputs and goes Home', async () => {
    const updateTriggerSpy = vi.spyOn(sampleTriggersBackend, 'updateTrigger')
    const createTriggerSpy = vi.spyOn(sampleTriggersBackend, 'createTrigger')
    renderScheduleAgentPage()
    fireEvent.change(await screen.findByLabelText('City'), { target: { value: 'Metro' } })
    fireEvent.change(screen.getByLabelText('Offer'), { target: { value: 'catering menu' } })
    fireEvent.click(screen.getByRole('button', { name: 'Activate agent' }))
    expect(await screen.findByText('Home screen')).toBeInTheDocument()
    expect(createTriggerSpy).not.toHaveBeenCalled()
    expect(updateTriggerSpy).toHaveBeenCalledWith('maps-leads', {
      agentId: 'maps-leads',
      cronExpression: '0 0 9 * * Mon-Fri',
      timezone: 'Asia/Jakarta',
      missedRunPolicy: 'run_once',
      inputs: { keyword: 'cafe', city: 'Metro', offer: 'catering menu' },
    })
  })

  it('creates a trigger without any inputs for an agent that has none', async () => {
    const createTriggerSpy = vi.spyOn(sampleTriggersBackend, 'createTrigger')
    renderScheduleAgentPage('leads-recap')
    await screen.findByText('Leads to sales recap')
    fireEvent.click(screen.getByRole('button', { name: 'Activate agent' }))
    expect(await screen.findByText('Home screen')).toBeInTheDocument()
    expect(createTriggerSpy).toHaveBeenCalledWith({
      agentId: 'leads-recap',
      cronExpression: '0 0 9 * * Mon-Fri',
      timezone: 'Asia/Jakarta',
      missedRunPolicy: 'run_once',
      inputs: {},
    })
  })

  it('does not activate while a required input is empty', async () => {
    const updateTriggerSpy = vi.spyOn(sampleTriggersBackend, 'updateTrigger')
    renderScheduleAgentPage()
    await screen.findByLabelText('Offer')
    fireEvent.click(screen.getByRole('button', { name: 'Activate agent' }))
    expect(screen.queryByText('Home screen')).not.toBeInTheDocument()
    expect(updateTriggerSpy).not.toHaveBeenCalled()
  })

  it('creates no trigger when running by hand, and pauses none that is not stored', async () => {
    const createTriggerSpy = vi.spyOn(sampleTriggersBackend, 'createTrigger')
    renderScheduleAgentPage('leads-recap')
    await screen.findByText('Leads to sales recap')
    fireEvent.click(screen.getByRole('radio', { name: 'By hand' }))
    fireEvent.click(screen.getByRole('button', { name: 'Activate agent' }))
    expect(await screen.findByText('Home screen')).toBeInTheDocument()
    expect(createTriggerSpy).not.toHaveBeenCalled()
  })

  it('pauses the stored trigger when switched to running by hand', async () => {
    const setEnabledSpy = vi.spyOn(sampleTriggersBackend, 'setTriggerEnabled')
    renderScheduleAgentPage('morning-digest')
    await screen.findByText('Morning email digest')
    fireEvent.click(screen.getByRole('radio', { name: 'By hand' }))
    fireEvent.click(screen.getByRole('button', { name: 'Activate agent' }))
    expect(await screen.findByText('Home screen')).toBeInTheDocument()
    expect(setEnabledSpy).toHaveBeenCalledWith('morning-digest', false)
  })

  it('stays open with the error when the trigger cannot be created', async () => {
    vi.spyOn(sampleTriggersBackend, 'createTrigger').mockRejectedValue(new BackendError('schedule', 'Bad schedule'))
    renderScheduleAgentPage('leads-recap')
    await screen.findByText('Leads to sales recap')
    fireEvent.click(screen.getByRole('button', { name: 'Activate agent' }))
    expect(await screen.findByRole('alert')).toHaveTextContent('Bad schedule')
    expect(screen.getByRole('dialog', { name: 'Run it on a schedule' })).toBeInTheDocument()
  })

  it('closes back to the run result on Escape', () => {
    renderScheduleAgentPage()
    fireEvent.keyDown(window, { key: 'Escape' })
    expect(screen.getByText('Run result screen')).toBeInTheDocument()
  })
})
