import { render, screen } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import type { RunEventRecord } from '@/api/types'
import { setLocale } from '@/i18n'
import { buildRunNarration } from './runNarration'
import { collectNodeTracks } from './runNodeTracks'
import type { RunStepTemplate } from './runProgress'
import { RunNarrationFeed } from './RunNarrationFeed'
import { ErrorExplanation } from './StepDetails'

const closedModel = { provider: 'openai', model: 'gpt-4o-mini', closes: '2027-01-14', replacement: 'gpt-5.4-mini' }
const error = 'OpenAI shut down the model gpt-4o-mini on 14 January 2027, so this step can no longer run.'
const template: RunStepTemplate[] = [{ id: 'write', label: 'Write the answer', nodeType: 'llm', detail: 'gpt-4o-mini' }]

function record(seq: number, event: Record<string, unknown>): RunEventRecord {
  return { runId: 'r1', seq, event, createdAt: `2027-01-20T10:00:0${seq}Z` } as RunEventRecord
}

const events: RunEventRecord[] = [
  record(1, { type: 'run_started' }),
  record(2, { type: 'node_started', node_id: 'write', frame: '' }),
  record(3, { type: 'node_failed', node_id: 'write', frame: '', error, error_type: 'model_closed', closed_model: closedModel, handled: false }),
  record(4, { type: 'run_failed', error, error_type: 'model_closed', closed_model: closedModel }),
]

describe('the run story of a step whose model was shut down', () => {
  it('names the model, the day and the replacement, in English and Indonesian', () => {
    const last = buildRunNarration(template, events).at(-1)
    expect(last?.text).toContain('OpenAI shut down gpt-4o-mini on 14 January 2027')
    expect(last?.closedModel).toEqual(closedModel)
    setLocale('id')
    expect(buildRunNarration(template, events).at(-1)?.text).toContain('OpenAI sudah menutup gpt-4o-mini pada 14 Januari 2027')
  })

  it('reaches the step details, which name the project workflow file to change', () => {
    const inWorkflow = { ...closedModel, workflow: 'store-total' }
    const failed = events.map((one) => (one.event.closed_model ? { ...one, event: { ...one.event, closed_model: inWorkflow } } : one))
    expect(collectNodeTracks(failed).get('write')?.executionsByFrame.get('')?.closedModel).toEqual(inWorkflow)
    render(
      <MemoryRouter>
        <ErrorExplanation rawError={error} stepDetail={null} errorType="model_closed" closedModel={inWorkflow} />
      </MemoryRouter>,
    )
    expect(screen.getByText('OpenAI shut down gpt-4o-mini on 14 January 2027')).toBeInTheDocument()
    expect(screen.getByText(/Change the model to gpt-5\.4-mini in the file of the project workflow store-total, then run it again\./)).toBeInTheDocument()
  })

  it('says it at the line of the helper agent whose step failed, with its name', () => {
    const helper = { ...closedModel, helper: 'Pricing' }
    const lead: RunStepTemplate[] = [{ id: 'ask', label: 'Ask for help', nodeType: 'agent', detail: null }]
    const helperRun: RunEventRecord[] = [
      record(1, { type: 'run_started' }),
      record(2, { type: 'node_started', node_id: 'ask', frame: '' }),
      record(3, { type: 'node_started', node_id: 'write', frame: 'ask.pricing[0]' }),
      record(4, { type: 'node_failed', node_id: 'write', frame: 'ask.pricing[0]', error, error_type: 'model_closed', closed_model: helper, handled: false }),
      record(5, { type: 'node_progress', node_id: 'ask', frame: '', name: 'subagent_failed', data: { workflow: 'pricing', index: 0 } }),
    ]
    const lines = buildRunNarration(lead, helperRun, (id) => (id === 'pricing' ? 'Pricing' : null))
    const { unmount } = render(<RunNarrationFeed lines={lines} placeholder="" onOpenApproval={() => undefined} />)
    expect(screen.getByText('Pricing could not help. OpenAI shut down gpt-4o-mini on 14 January 2027')).toBeInTheDocument()
    expect(screen.getByText(/Open the agent Pricing and switch its steps to gpt-5\.4-mini with one click, then run it again\./)).toBeInTheDocument()
    unmount()
    setLocale('id')
    render(<RunNarrationFeed lines={buildRunNarration(lead, helperRun, (id) => (id === 'pricing' ? 'Pricing' : null))} placeholder="" onOpenApproval={() => undefined} />)
    expect(screen.getByText(/OpenAI sudah menutup gpt-4o-mini pada 14 Januari 2027/)).toBeInTheDocument()
    expect(screen.getByText(/Buka agent Pricing, ganti langkahnya ke gpt-5\.4-mini/)).toBeInTheDocument()
  })
})
