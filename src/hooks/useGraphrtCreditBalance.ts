import { getGraphrtCreditBalance, type CreditBalance } from '@/api/graphrtCredit'
import { useAsyncData, type AsyncDataState } from './useAsyncData'

/**
 * The balance of the wallet Graphrt Credit charges. `data` is null while it loads and when Graphrt
 * Credit is not connected; `error` when the router cannot be asked (offline, token no longer accepted).
 * Reload it after the token changes.
 */
export function useGraphrtCreditBalance(): AsyncDataState<CreditBalance | null> {
  return useAsyncData(getGraphrtCreditBalance, [])
}
