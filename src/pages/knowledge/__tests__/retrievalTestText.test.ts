import { previewText, splitMatches } from '../retrievalTestText'

describe('splitMatches', () => {
  it('marks whole matched words in any case', () => {
    expect(splitMatches('Free DELIVERY, delivery-fee and redelivery', ['delivery'])).toEqual([
      { text: 'Free ', isMatch: false },
      { text: 'DELIVERY', isMatch: true },
      { text: ', ', isMatch: false },
      { text: 'delivery', isMatch: true },
      { text: '-fee and redelivery', isMatch: false },
    ])
  })

  it('prefers the longer word and handles accents and text without matches', () => {
    expect(splitMatches('ongkirnya gratis', ['ongkir', 'ongkirnya']).filter((part) => part.isMatch)).toEqual([{ text: 'ongkirnya', isMatch: true }])
    expect(splitMatches('Café crème', ['crème'])).toEqual([
      { text: 'Café ', isMatch: false },
      { text: 'crème', isMatch: true },
    ])
    expect(splitMatches('Nothing here', [])).toEqual([{ text: 'Nothing here', isMatch: false }])
    // Terms are matched literally, not as patterns.
    expect(splitMatches('a+b abc', ['a.c', 'b+'])).toEqual([{ text: 'a+b abc', isMatch: false }])
  })
})

describe('previewText', () => {
  const long = `${'Intro words go here. '.repeat(30)}The delivery fee is waived above thirty boxes. ${'Closing words. '.repeat(30)}`

  it('keeps short text whole', () => {
    expect(previewText('Short text', ['text'], 100)).toBe('Short text')
  })

  it('starts shortly before the first match and marks the cuts', () => {
    const preview = previewText(long, ['delivery'], 200)
    expect(preview.startsWith('…')).toBe(true)
    expect(preview.endsWith('…')).toBe(true)
    expect(preview).toContain('delivery fee')
    expect(preview.length).toBeLessThanOrEqual(202)
  })

  it('starts at the beginning without a match', () => {
    const preview = previewText(long, [], 120)
    expect(preview.startsWith('Intro')).toBe(true)
    expect(preview.endsWith('…')).toBe(true)
  })
})
