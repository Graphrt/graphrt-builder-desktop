import { render, screen, waitFor } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { getDefaultModel } from '@/api/credentials'
import { resetSampleCredentials } from '@/api/sampleBackend/credentials'
import { modelChoiceKey } from '@/lib/modelChoices'
import { selectValue } from '@/test/selectUtils'
import { ModelPickerChip, modelInUse } from './ModelPickerChip'

/** The preview's day (`src/api/sampleBackend/modelLifecycle.ts`): never the real date. */
function pretendItIs(day: string) {
  localStorage.setItem('graphrt.sample.today', day)
}

const saved = { provider: 'openai', name: 'gpt-4o-mini' } as const
const closing = { provider: 'openai', model: 'gpt-4o-mini', closes: '2027-01-14', replacement: 'gpt-5.4-mini', answeredBy: null, price: null, replacementPrice: null, steps: [] }

beforeEach(() => resetSampleCredentials())
afterEach(() => localStorage.removeItem('graphrt.sample.today'))

describe('the builder\'s model picker', () => {
  it('shows the model the builder really uses after the closing day, and keeps the saved default', async () => {
    pretendItIs('2027-01-20')
    render(
      <MemoryRouter>
        <ModelPickerChip label="Model the builder uses" />
      </MemoryRouter>,
    )
    const picker = await screen.findByRole('combobox')
    await waitFor(() => expect(selectValue(picker)).toBe(modelChoiceKey({ provider: 'openai', name: 'gpt-5.4-mini' })))
    expect(await getDefaultModel()).toEqual(saved)
  })

  it('shows the saved default before the closing day', async () => {
    pretendItIs('2027-01-13')
    render(
      <MemoryRouter>
        <ModelPickerChip label="Model the builder uses" />
      </MemoryRouter>,
    )
    const picker = await screen.findByRole('combobox')
    // Give the closing answer time to arrive: it must not change the value.
    await new Promise((resolve) => setTimeout(resolve, 30))
    expect(selectValue(picker)).toBe(modelChoiceKey(saved))
  })

  it('uses the replacement only for the saved model, and only once it closed', () => {
    expect(modelInUse(saved, { ...closing, closed: true })).toEqual({ provider: 'openai', name: 'gpt-5.4-mini' })
    expect(modelInUse(saved, { ...closing, closed: false })).toEqual(saved)
    expect(modelInUse(saved, null)).toEqual(saved)
    expect(modelInUse({ provider: 'openai', name: 'gpt-5.4' }, { ...closing, closed: true })).toEqual({ provider: 'openai', name: 'gpt-5.4' })
  })
})
