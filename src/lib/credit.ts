import { formatNumber } from '@/i18n/format'

/** "Rp 12,500" / "Rp 12.500": whole credits (1 credit = Rp 1) in the current language. */
export function formatCredits(credits: number): string {
  return `Rp ${formatNumber(credits)}`
}
