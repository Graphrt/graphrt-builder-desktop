import { withProvider } from '../ModelField'

describe('picking a model in the step editor', () => {
  it('leaves the thinking setting out when the provider changes, and keeps the other settings', () => {
    const switched = { provider: 'deepseek', name: 'deepseek-flash', completion_params: { temperature: 0.2, thinking: { type: 'disabled' } } }
    expect(withProvider(switched, 'openai', 'gpt-5.4-mini')).toEqual({ provider: 'openai', name: 'gpt-5.4-mini', completion_params: { temperature: 0.2 } })
    expect(withProvider({ ...switched, completion_params: { thinking: { type: 'disabled' } } }, 'azure-openai', 'my-gpt')).toEqual({ provider: 'azure-openai', name: 'my-gpt' })
    // The same provider keeps it, and a model without it is only renamed.
    expect(withProvider(switched, 'deepseek', 'deepseek-v4-pro').completion_params).toEqual({ temperature: 0.2, thinking: { type: 'disabled' } })
    expect(withProvider({ provider: 'openai', name: 'gpt-5.4' }, 'anthropic', 'claude-haiku-5-5')).toEqual({ provider: 'anthropic', name: 'claude-haiku-5-5' })
  })
})
