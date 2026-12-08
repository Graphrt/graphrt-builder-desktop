import { BackendError } from '../client'
import { MIN_TOP_UP_IDR, type CreditBalance, type TopUpOutcome } from '../graphrtCredit'
import { isSampleProviderConfigured, sampleCredentialsBackend } from './credentials'
import { requireText, respondWith } from './sampleResponse'

/**
 * Sample Graphrt Credit for the browser preview and tests. Signing in with the account always works (a test can make
 * the next sign in fail); a pasted token containing "wrong" is refused, one containing "low" has a low balance, one
 * containing "empty" has none; any other has 12.500 credits.
 *
 * The top up follows the contract the router is asked to provide (`POST /v1/topups`): the amount must be at least
 * Rp 50.000, and `topUpAnswer` stands for what the router says (it has no top up yet by default in tests that set it).
 */
let sampleToken: string | null = null
let usesAccount = false
let nextSignInFailure: string | null = null
let topUpAnswer: 'opened' | Exclude<TopUpOutcome['status'], 'busy'> | 'busy' = 'opened'
let paidCredits = 0
let pendingCredits = 0

const ACCOUNT_TOKEN = 'account'

function balanceFor(token: string): CreditBalance {
  const base = { low: false, isTeamWallet: false, canUse: true, canTopUp: true, trialStatus: 'active' }
  if (token.includes('empty')) return { ...base, credits: paidCredits, low: paidCredits < 2_000, trialStatus: 'used_up' }
  if (token.includes('low')) return { ...base, credits: 850 + paidCredits, low: 850 + paidCredits < 2_000 }
  return { ...base, credits: 12_500 + paidCredits }
}

export const sampleGraphrtCredit = {
  async connect(token: string, routerUrl: string | null): Promise<CreditBalance> {
    const pasted = requireText(token, 'Paste your Graphrt token')
    if (routerUrl && !/^https:\/\//i.test(routerUrl.trim())) throw new BackendError('invalid_input', 'the Graphrt router address must use https://')
    if (pasted.includes('wrong')) throw new BackendError('credentials', 'Graphrt Credit did not accept this token')
    await sampleCredentialsBackend.setApiKey('graphrt', pasted)
    sampleToken = pasted
    usesAccount = false
    return balanceFor(pasted)
  },
  async signIn(): Promise<CreditBalance> {
    if (nextSignInFailure) {
      const message = nextSignInFailure
      nextSignInFailure = null
      throw new BackendError('credentials', message)
    }
    await sampleCredentialsBackend.setApiKey('graphrt', 'graphrt-account:collab')
    sampleToken = ACCOUNT_TOKEN
    usesAccount = true
    return balanceFor(ACCOUNT_TOKEN)
  },
  usesAccount: (): Promise<boolean> => respondWith(() => usesAccount && isSampleProviderConfigured('graphrt')),
  balance: (): Promise<CreditBalance | null> =>
    respondWith(() => (isSampleProviderConfigured('graphrt') && sampleToken ? balanceFor(sampleToken) : null)),
  confirm: (): Promise<void> => respondWith(() => undefined),
  startTopUp: (amountIdr: number): Promise<TopUpOutcome> =>
    respondWith((): TopUpOutcome => {
      if (!isSampleProviderConfigured('graphrt')) throw new BackendError('invalid_input', 'Graphrt Credit is not connected')
      if (!Number.isInteger(amountIdr) || amountIdr < MIN_TOP_UP_IDR) return { status: 'amount_too_low', minimumIdr: MIN_TOP_UP_IDR }
      if (topUpAnswer === 'amount_too_low') return { status: 'amount_too_low', minimumIdr: MIN_TOP_UP_IDR }
      if (topUpAnswer === 'busy') return { status: 'busy', retryAfterSecs: 42 }
      if (topUpAnswer !== 'opened') return { status: topUpAnswer }
      pendingCredits = amountIdr
      return { status: 'opened', topupId: 'sample-topup', amountIdr, feeIdr: 0, totalIdr: amountIdr, paymentUrl: 'https://billing.graphrt.example/pay/sample' }
    }),
  /** Test helpers: what the router answers to the next top ups, the payment arriving, and a failing sign in. */
  setTopUpAnswer(answer: 'opened' | TopUpOutcome['status']): void {
    topUpAnswer = answer
  },
  payPendingTopUp(): void {
    paidCredits += pendingCredits
    pendingCredits = 0
  },
  failNextSignIn(message: string): void {
    nextSignInFailure = message
  },
  reset(): void {
    sampleToken = null
    usesAccount = false
    nextSignInFailure = null
    topUpAnswer = 'opened'
    paidCredits = 0
    pendingCredits = 0
  },
}
