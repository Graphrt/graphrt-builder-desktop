import { withoutRepeatedParagraphs } from './explanationParagraphs'

const summary = 'This agent finds businesses on Google Maps and asks you before each WhatsApp message.'

describe('withoutRepeatedParagraphs', () => {
  it('shows a summary once when the repair round writes it again', () => {
    const paragraphs = [
      { stage: 'drafting', text: summary },
      { stage: 'repairing', text: `${summary.replace('and asks', '\nand  asks')} ` },
    ]
    expect(withoutRepeatedParagraphs(paragraphs)).toEqual([paragraphs[0]])
  })

  it('does not show the repair paragraph while it still streams the same words', () => {
    const paragraphs = [
      { stage: 'drafting', text: summary },
      { stage: 'repairing', text: summary.slice(0, 30) },
    ]
    expect(withoutRepeatedParagraphs(paragraphs)).toEqual([paragraphs[0]])
  })

  it('keeps the longer paragraph when the repair continues the draft', () => {
    const paragraphs = [
      { stage: 'drafting', text: summary },
      { stage: 'repairing', text: `${summary} It ends with a report.` },
    ]
    expect(withoutRepeatedParagraphs(paragraphs)).toEqual([paragraphs[1]])
  })

  it('keeps paragraphs that say different things', () => {
    const paragraphs = [
      { stage: 'drafting', text: summary },
      { stage: 'repairing', text: 'I fixed the step that sends the message.' },
    ]
    expect(withoutRepeatedParagraphs(paragraphs)).toEqual(paragraphs)
  })
})
