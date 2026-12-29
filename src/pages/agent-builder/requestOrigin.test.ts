import { originOf } from './requestOrigin'

const prefill = 'The step "Read payroll" failed: column Gaji Pokok not found in gaji.xlsx. Please fix this step.'

describe('originOf', () => {
  it('is typed when the app put nothing in the box', () => {
    expect(originOf('Skip places with fewer than 50 reviews', [])).toBe('typed')
  })

  it('stays the app\'s after an edit, also when the box was emptied and the text pasted back', () => {
    expect(originOf(prefill, [prefill])).toBe('generated')
    expect(originOf(`${prefill} Keep the rest.`, [prefill])).toBe('generated')
    expect(originOf('Please look: column Gaji Pokok not found in it', [prefill])).toBe('generated')
  })

  it('remembers every prefill of the open chat, so a failed send pasted again stays the app\'s', () => {
    const second = 'Ask the builder about the step Send offer to every cafe'
    expect(originOf(prefill, [prefill, second])).toBe('generated')
    expect(originOf(second, [prefill, second])).toBe('generated')
  })

  it('counts one shared long word as a match: compact JSON or a long file name', () => {
    const json = 'The step failed: {"customer":"Budi","total":4250000} is not valid'
    expect(originOf('Fix {"customer":"Budi","total":4250000} please', [json])).toBe('generated')
    expect(originOf('Use laporan_gaji_karyawan_2026.xlsx', ['Read laporan_gaji_karyawan_2026.xlsx failed'])).toBe('generated')
  })

  it('is typed when the person typed over the prefilled text', () => {
    expect(originOf('Send it with WhatsApp instead', [prefill])).toBe('typed')
    expect(originOf('Fix this step please', [prefill])).toBe('typed')
  })

  it('compares a short prefill as a whole', () => {
    expect(originOf('About the step Send offer', ['About the step'])).toBe('generated')
    expect(originOf('About something else', ['About the step'])).toBe('typed')
  })
})
