import { callBackend, hasRealBackend } from './client'
import { sampleGraphrtCredit } from './sampleBackend/graphrtCredit'

/** The wallet Graphrt Credit charges, as the Connections card and the low-credit banner show it. */
export interface CreditBalance {
  /** Whole credits available (1 credit = Rp 1). Below zero only for a small overdraft. */
  credits: number
  /** The router says the balance is low. */
  low: boolean
  /** The person may top this wallet up: always their own, a team's only when they own the team. */
  canTopUp: boolean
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

/** The smallest top up, in rupiah (= credits). The router enforces it too. */
export const MIN_TOP_UP_IDR = 50_000

/**
 * What asking for a top up led to. `opened`: the payment page is open in the browser (in Studio the page opens `paymentUrl` itself). The rest are reasons for
 * the screen to word, not errors: the router has no top up yet (`unavailable`), only a team owner may
 * (`not_owner`), the amount is under the minimum, the sign in ended, or the service is busy.
 */
export type TopUpOutcome =
  | { status: 'opened'; topupId: string | null; amountIdr: number; feeIdr: number | null; totalIdr: number | null; paymentUrl: string }
  | { status: 'unavailable' }
  | { status: 'not_owner' }
  | { status: 'amount_too_low'; minimumIdr: number }
  | { status: 'amount_out_of_range' }
  | { status: 'sign_in_needed' }
  | { status: 'account_needed' }
  /** Too many tries or the payment service is busy; `retryAfterSecs` is the router's `Retry-After` when it gave one. */
  | { status: 'busy'; retryAfterSecs: number | null }
  | { status: 'gateway_rejected' }
  | { status: 'try_again' }

/**
 * Asks the router for a payment session to top up the wallet Graphrt Credit charges, and opens the payment page it
 * returns in the default browser (the address is the router's, never one sent from here).
 *
 * @param amountIdr - Whole rupiah, which is the credit that arrives (number)
 * @returns What happened (Promise<TopUpOutcome>)
 * @throws BackendError - `credentials` when the sign in ended, `model` when the router cannot be reached, `invalid_input` when Graphrt Credit is not connected
 */
export function startGraphrtTopUp(amountIdr: number): Promise<TopUpOutcome> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleGraphrtCredit.startTopUp(amountIdr)
  return callBackend('start_graphrt_top_up', { amountIdr })
}

/**
 * "Sign in" on the Graphrt Credit card: signs in to the Graphrt account in the browser (nothing is asked again when
 * already signed in), checks with the router, and only then turns Graphrt Credit on. No token is typed.
 *
 * @returns The balance of the wallet (Promise<CreditBalance>)
 * @throws BackendError - `credentials` when the sign in does not finish or the router does not accept the account, `model` when it cannot be reached
 */
export function signInGraphrtCredit(): Promise<CreditBalance> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleGraphrtCredit.signIn()
  return callBackend('sign_in_graphrt_credit')
}

/** Whether Graphrt Credit is signed in with the Graphrt account (rather than a pasted token). */
export function graphrtCreditUsesAccount(): Promise<boolean> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleGraphrtCredit.usesAccount()
  return callBackend('graphrt_credit_uses_account')
}
