import { render, screen } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import type { RunEventRecord } from '@/api/types'
import { setLocale } from '@/i18n'
import { buildRunNarration } from './runNarration'
import { collectNodeTracks } from './runNodeTracks'
import type { RunStepTemplate } from './runProgress'
import { originalMessage, withoutBadRequestLabel } from './runErrorText'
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

  it('names DeepSeek for its retired names, in English and Indonesian', () => {
    const deepseek = { provider: 'deepseek', model: 'deepseek-chat', closes: '2026-07-24', replacement: 'deepseek-flash' }
    const failed = events.map((one) => (one.event.closed_model ? { ...one, event: { ...one.event, closed_model: deepseek } } : one))
    expect(buildRunNarration(template, failed).at(-1)?.text).toContain('DeepSeek shut down deepseek-chat on 24 July 2026')
    const { unmount } = render(
      <MemoryRouter>
        <ErrorExplanation rawError="DeepSeek shut down the model deepseek-chat on 24 July 2026" stepDetail={null} errorType="model_closed" closedModel={deepseek} />
      </MemoryRouter>,
    )
    expect(screen.getByText(/Open the agent and switch its steps to deepseek-flash with one click, then run it again\./)).toBeInTheDocument()
    unmount()
    setLocale('id')
    expect(buildRunNarration(template, failed).at(-1)?.text).toContain('DeepSeek sudah menutup deepseek-chat pada 24 Juli 2026')
    render(
      <MemoryRouter>
        <ErrorExplanation rawError="DeepSeek shut down the model deepseek-chat on 24 July 2026" stepDetail={null} errorType="model_closed" closedModel={deepseek} />
      </MemoryRouter>,
    )
    expect(screen.getByText(/Buka agent ini, ganti langkahnya ke deepseek-flash dengan satu klik/)).toBeInTheDocument()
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

  it('shows only the provider\'s own words as the original message, in English and Indonesian', () => {
    const said = 'The model `gpt-4o-mini` does not exist or you do not have access to it.'
    const stored = `${error} Open the agent and switch its steps to gpt-5.4-mini. OpenAI said: ${said}`
    const withWords = { ...closedModel, providerMessage: said }
    for (const locale of ['en', 'id'] as const) {
      setLocale(locale)
      const { unmount } = render(
        <MemoryRouter>
          <ErrorExplanation rawError={stored} stepDetail={null} errorType="model_closed" closedModel={withWords} />
        </MemoryRouter>,
      )
      const box = screen.getByText(locale === 'en' ? 'Original message' : 'Pesan asli').nextElementSibling
      expect(box?.textContent).toBe(said)
      expect(screen.queryByText(/shut down the model/)).not.toBeInTheDocument()
      unmount()
      const lines = buildRunNarration(template, events.map((one) => (one.event.closed_model ? { ...one, event: { ...one.event, error: stored, closed_model: withWords } } : one)))
      const feed = render(<RunNarrationFeed lines={lines} placeholder="" onOpenApproval={() => undefined} />)
      for (const label of screen.getAllByText(locale === 'en' ? 'Original message' : 'Pesan asli')) expect(label.nextElementSibling?.textContent).toBe(said)
      expect(screen.queryByText(/shut down the model|bad request/)).not.toBeInTheDocument()
      feed.unmount()
    }
  })

  it('keeps the app\'s sentence and graphrt\'s labels out of the original message', () => {
    const said = 'The model `gpt-4o-mini` does not exist or you do not have access to it.'
    // Stored by 0.4.15: the provider's words only after "OpenAI said: ", with graphrt's "bad request" label.
    const older = `${error} Open the agent and switch its steps to gpt-5.4-mini. OpenAI said: bad request: ${said}`
    expect(originalMessage(older, 'model_closed', closedModel)).toBe(said)
    // No words from the provider (graphrt refused to call a model without a price): nothing to show.
    expect(originalMessage(error, 'model_closed', { ...closedModel, providerMessage: '' })).toBe('')
    expect(originalMessage(error, 'model_closed', closedModel)).toBe('')
    // A model that does not exist, not on the list: the answer without "bad request".
    expect(originalMessage('bad request: The model `gpt-4o-mni` does not exist', 'model_bad_request', null)).toBe('The model `gpt-4o-mni` does not exist')
    expect(originalMessage('iteration item 2 failed: bad request: Model Not Exist', 'model_bad_request', null)).toBe('iteration item 2 failed: Model Not Exist')
    // Other kinds keep their text as it is.
    expect(originalMessage('bad request: something', 'model_auth', null)).toBe('bad request: something')
    // The run's own error carries graphrt's kind in front.
    expect(withoutBadRequestLabel('model_bad_request: bad request: Model Not Exist')).toBe('Model Not Exist')
    expect(withoutBadRequestLabel('model_auth: authentication failed: wrong key')).toBe('model_auth: authentication failed: wrong key')
    expect(withoutBadRequestLabel('http: 400 bad request: nope')).toBe('http: 400 bad request: nope')
  })

  it('shows no "bad request" for a model the provider does not know', () => {
    render(
      <MemoryRouter>
        <ErrorExplanation rawError="bad request: The model `gpt-4o-mni` does not exist or you do not have access to it." stepDetail={null} errorType="model_bad_request" />
      </MemoryRouter>,
    )
    expect(screen.getByText('Original message').nextElementSibling?.textContent).toBe('The model `gpt-4o-mni` does not exist or you do not have access to it.')
    expect(screen.queryByText(/bad request/i)).not.toBeInTheDocument()
  })
})
