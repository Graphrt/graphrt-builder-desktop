import type { FlowStep, FlowSummary } from '@/api/types'
import { setLocale } from '@/i18n'
import { iteratesOverPlaces, testButtonLabel } from './testButtonLabel'

function step(nodeType: string, title: string): FlowStep {
  return { id: title, nodeType, title, detail: '', needsApproval: false, depth: 0 }
}

function summary(steps: FlowStep[], inputLabel = 'Brand Name'): FlowSummary {
  return { steps, inputs: [{ name: 'brand_name', label: inputLabel, required: true }], modelProviders: [], env: [] }
}

const reportAgent = summary([step('llm', 'Write the tables'), step('llm', 'Write the insight')])
const placesAgent = summary([step('http-request', 'Search places'), step('iteration', 'For each place'), step('llm', 'Score the place')], 'City')

describe('testButtonLabel', () => {
  afterEach(() => setLocale('en'))

  it('says "Test this agent" for an agent that has nothing to do with places', () => {
    expect(testButtonLabel(reportAgent)).toBe('Test this agent')
    expect(iteratesOverPlaces(reportAgent)).toBe(false)
  })

  it('says "Test with 1 place" only for an agent that goes through places one at a time', () => {
    expect(testButtonLabel(placesAgent)).toBe('Test with 1 place')
  })

  it('needs a loop: a step that only mentions places is not enough, nor a loop over other items', () => {
    expect(testButtonLabel(summary([step('http-request', 'Search places')]))).toBe('Test this agent')
    expect(testButtonLabel(summary([step('iteration', 'For each unpaid row')]))).toBe('Test this agent')
    expect(testButtonLabel(summary([step('iteration', 'For each workplace')]))).toBe('Test this agent')
  })

  it('is neutral while the steps are still loading', () => {
    expect(testButtonLabel(null)).toBe('Test this agent')
  })

  it('reads the same in Indonesian', () => {
    setLocale('id')
    expect(testButtonLabel(reportAgent)).toBe('Uji coba agent ini')
    expect(testButtonLabel(placesAgent)).toBe('Uji coba 1 tempat')
    expect(testButtonLabel(summary([step('iteration', 'Untuk setiap tempat')]))).toBe('Uji coba 1 tempat')
  })
})
