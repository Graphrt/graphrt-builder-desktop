import { BackendError } from '../client'
import type { CreditBalance } from '../graphrtCredit'
import { isSampleProviderConfigured, sampleCredentialsBackend } from './credentials'
import { requireText, respondWith } from './sampleResponse'

/**
 * Sample Graphrt Credit for the browser preview and tests. A token containing "wrong" is refused,
 * one containing "low" has a low balance, one containing "empty" has none; any other has 12.500 credits.
 */
let sampleToken: string | null = null

function balanceFor(token: string): CreditBalance {
  if (token.includes('empty')) return { credits: 0, low: true, topUpUrl: 'https://billing.graphrt.example/top-up', isTeamWallet: false, canUse: true, trialStatus: 'used_up' }
  if (token.includes('low')) return { credits: 850, low: true, topUpUrl: 'https://billing.graphrt.example/top-up', isTeamWallet: false, canUse: true, trialStatus: 'active' }
  return { credits: 12_500, low: false, topUpUrl: 'https://billing.graphrt.example/top-up', isTeamWallet: false, canUse: true, trialStatus: 'active' }
}

export const sampleGraphrtCredit = {
  async connect(token: string, routerUrl: string | null): Promise<CreditBalance> {
    const pasted = requireText(token, 'Paste your Graphrt token')
    if (routerUrl && !/^https:\/\//i.test(routerUrl.trim())) throw new BackendError('invalid_input', 'the Graphrt router address must use https://')
    if (pasted.includes('wrong')) throw new BackendError('credentials', 'Graphrt Credit did not accept this token')
    await sampleCredentialsBackend.setApiKey('graphrt', pasted)
    sampleToken = pasted
    return balanceFor(pasted)
  },
  balance: (): Promise<CreditBalance | null> =>
    respondWith(() => (isSampleProviderConfigured('graphrt') && sampleToken ? balanceFor(sampleToken) : null)),
  confirm: (): Promise<void> => respondWith(() => undefined),
  openTopUp: (): Promise<void> => respondWith(() => undefined),
}
