/**
 * Whole rupiah as people write it in Indonesia: `Rp 1.250`. Amounts the router gives are whole
 * rupiah already, so nothing is rounded here.
 *
 * @param amount - Whole rupiah (number, 0 or more)
 * @returns The amount with dot thousands (string)
 *
 * @example
 * formatRupiah(1250) // "Rp 1.250"
 */
export function formatRupiah(amount: number): string {
  const whole = Math.max(0, Math.round(Number.isFinite(amount) ? amount : 0))
  return `Rp ${new Intl.NumberFormat('id-ID').format(whole)}`
}

/**
 * A cost range for a sentence: one figure when low and high are the same, else `Rp 280 – Rp 640`.
 */
export function formatRupiahRange(low: number, high: number): string {
  return low === high ? formatRupiah(low) : `${formatRupiah(low)} – ${formatRupiah(high)}`
}
