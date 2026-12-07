import { callBackend, hasRealBackend } from './client'
import { sampleGraphrtCredit } from './sampleBackend/graphrtCredit'

/** The wallet Graphrt Credit charges, as the Connections card and the low-credit banner show it. */
export interface CreditBalance {
  /** Whole credits available (1 credit = Rp 1). Below zero only for a small overdraft. */
  credits: number
  /** The router says the balance is low. */
  low: boolean
  /** Where to top up (https), when the router says. */
  topUpUrl: string | null
  /** The wallet is the team's (Graphrt Studio) rather than the person's own. */
  isTeamWallet: boolean
  /** The person may spend this wallet. False for a viewer of a team, who only sees the balance. */
  canUse: boolean
  /** The free credit of a personal wallet: unclaimed, active, used_up or expired. */
  trialStatus: string | null
}

/**
 * "Connect" on the Graphrt Credit card: the backend asks the router for the wallet with the token (no model call, no
 * credit spent) and saves the token (OS credential store) only when the router accepts it.
 *
 * @param token - The Graphrt token (string)
 * @param routerUrl - Another router's https address, or null for the public one (string | null)
 * @returns The balance of the wallet (Promise<CreditBalance>)
 * @throws BackendError - `invalid_input` for an empty token or an address that is not https, `credentials` when the router does not accept the token, `model` when it cannot be reached
 */
export function connectGraphrtCredit(token: string, routerUrl: string | null): Promise<CreditBalance> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleGraphrtCredit.connect(token, routerUrl)
  return callBackend('connect_graphrt_credit', { token, routerUrl })
}

/**
 * The balance of the wallet Graphrt Credit charges.
 *
 * @returns The balance, or null while Graphrt Credit is not connected (Promise<CreditBalance | null>)
 * @throws BackendError - `credentials` when the router no longer accepts the token, `model` when it cannot be reached
 */
export function getGraphrtCreditBalance(): Promise<CreditBalance | null> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleGraphrtCredit.balance()
  return callBackend('get_graphrt_credit_balance')
}

/**
 * The person agreed to the expensive step the router asked about: the next request of this person says
 * so, with the router's one time confirm token when the refusal carried one.
 */
export function confirmGraphrtCreditStep(confirmToken: string | null = null): Promise<void> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleGraphrtCredit.confirm()
  return callBackend('confirm_graphrt_credit_step', { confirmToken })
}

/**
 * Opens the page where the wallet is topped up, in the default browser (the address is the router's,
 * never one sent from here).
 *
 * @throws BackendError - `invalid_input` when the router named no top up page
 */
export function openGraphrtTopUpPage(): Promise<void> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleGraphrtCredit.openTopUp()
  return callBackend('open_graphrt_top_up_page')
}
