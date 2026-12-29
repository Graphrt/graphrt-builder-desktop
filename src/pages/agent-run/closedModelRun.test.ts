import type { RunEventRecord } from '@/api/types'
import { setLocale } from '@/i18n'
import { buildRunNarration } from './runNarration'
import type { RunStepTemplate } from './runProgress'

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
})
