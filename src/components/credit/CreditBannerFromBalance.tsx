import { useGraphrtCreditBalance } from '@/hooks/useGraphrtCreditBalance'
import { LowCreditBanner } from './LowCreditBanner'

/** The low-credit banner for a screen that has no balance of its own (the balance is read here). */
export function CreditBannerFromBalance() {
  const { data, reload } = useGraphrtCreditBalance()
  return <LowCreditBanner balance={data} onBalanceChanged={() => void reload()} />
}
