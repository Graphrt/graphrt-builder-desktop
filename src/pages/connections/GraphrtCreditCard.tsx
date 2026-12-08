import { BackendError } from '@/api/client'
import type { CreditBalance } from '@/api/graphrtCredit'
import { TopUpButton } from '@/components/credit/TopUpDialog'
import { Button } from '@/components/ui'
import { formatCredits } from '@/lib/credit'
import { messages } from '@/i18n'
import { ConnectionCard } from './ConnectionCard'
import type { ModelConnection } from './modelConnections'

interface GraphrtCreditCardProps {
  connection: ModelConnection
  /** The wallet, null while it loads or when it could not be read. */
  balance: CreditBalance | null
  isBalanceLoading: boolean
  /** Why the balance could not be read, when it could not. */
  balanceError: Error | null
  /** Signed in with the Graphrt account (rather than a pasted token). */
  usesAccount: boolean
  isMakingDefault: boolean
  isRemoving: boolean
  onSetUp: () => void
  onMakeDefault: () => void
  onRemove: () => void
  /** The balance changed (a payment arrived): read it again. */
  onBalanceChanged: () => void
}

/**
 * The Graphrt Credit card, first among the AI models: pay with credit instead of a key of your
 * own. Connected, it shows the balance and a Top up button (which asks the router for a payment page);
 * "Use by default" works like on the key cards, and a person signed in with their account has "Sign out"
 * where a token has "Replace" and "Remove". When the sign in ended the card says so and offers "Sign in again".
 * Credit and own keys are separate choices: nothing here moves between them.
 */
export function GraphrtCreditCard({ connection, balance, isBalanceLoading, balanceError, usesAccount, isMakingDefault, isRemoving, onSetUp, onMakeDefault, onRemove, onBalanceChanged }: GraphrtCreditCardProps) {
  const t = messages().graphrtCredit
  const isConnected = connection.state !== 'available'
  const balanceText = balance
    ? (balance.isTeamWallet ? t.cardConnectedTeam : t.cardConnectedPersonal)(formatCredits(balance.credits))
    : isBalanceLoading
      ? t.balanceLoading
      : t.balanceUnavailable
  // The router no longer accepts the account: say so plainly, with the way to fix it.
  const needsSignIn = !balance && usesAccount && balanceError instanceof BackendError && balanceError.code === 'credentials'
  const description = needsSignIn ? t.signInEnded : balance && !balance.canUse ? `${balanceText}. ${t.viewerCannotUse}` : balanceText
  const shown: ModelConnection = { ...connection, connectedDescription: description, connectedLabel: balance?.low ? t.lowBadge : connection.connectedLabel }

  const footer = isConnected ? (
    <>
      {connection.state === 'connected' && (
        <Button size="sm" variant="secondary" aria-label={messages().connections.useNameByDefault(connection.name)} onClick={onMakeDefault} disabled={isMakingDefault}>
          {isMakingDefault ? messages().connections.saving : messages().connections.useByDefault}
        </Button>
      )}
      {balance?.canTopUp && <TopUpButton isTeamWallet={balance.isTeamWallet} onBalanceChanged={onBalanceChanged} />}
      <span className="ml-auto flex items-center gap-1">
        {needsSignIn ? (
          <Button size="sm" variant="secondary" onClick={onSetUp}>
            {t.signInAgain}
          </Button>
        ) : (
          !usesAccount && (
            <Button size="sm" variant="ghost" aria-label={messages().connections.replaceKeyName(connection.name)} onClick={onSetUp}>
              {messages().connections.replaceKey}
            </Button>
          )
        )}
        <Button size="sm" variant="ghost" aria-label={usesAccount ? t.signOutLabel : messages().connections.removeKeyName(connection.name)} onClick={onRemove} disabled={isRemoving} className="!text-danger hover:!bg-danger-tint">
          {isRemoving ? messages().connections.removing : usesAccount ? t.signOut : messages().connections.remove}
        </Button>
      </span>
    </>
  ) : undefined
  return <ConnectionCard connection={shown} onSetUp={onSetUp} footer={footer} />
}
