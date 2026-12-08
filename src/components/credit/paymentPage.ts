import { getHost } from '@/host'

/**
 * Whether this page opens the payment page itself. In Graphrt Studio the backend runs on a server that has no browser
 * of the person's, so the page opens the address the backend returns; the desktop app's backend opens it.
 */
export function pageOpensPaymentPage(): boolean {
  return getHost().kind === 'web'
}
