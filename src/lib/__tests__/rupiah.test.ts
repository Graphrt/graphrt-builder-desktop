import { formatRupiah, formatRupiahRange } from '../rupiah'

describe('formatRupiah', () => {
  it('writes whole rupiah with dot thousands', () => {
    expect(formatRupiah(0)).toBe('Rp 0')
    expect(formatRupiah(999)).toBe('Rp 999')
    expect(formatRupiah(1250)).toBe('Rp 1.250')
    expect(formatRupiah(12345678)).toBe('Rp 12.345.678')
  })

  it('never shows a negative or broken amount', () => {
    expect(formatRupiah(-5)).toBe('Rp 0')
    expect(formatRupiah(Number.NaN)).toBe('Rp 0')
  })

  it('shows one figure for a range that is a single value', () => {
    expect(formatRupiahRange(300, 300)).toBe('Rp 300')
    expect(formatRupiahRange(300, 1500)).toBe('Rp 300 – Rp 1.500')
  })
})
