import { useState } from 'react'
import { openGraphrtTopUpPage, type CreditBalance } from '@/api/graphrtCredit'
import { Button } from '@/components/ui'
import { describeError } from '@/lib/agentDisplay'
import { formatCredits } from '@/lib/credit'
import { messages } from '@/i18n'
import { ConnectionCard } from './ConnectionCard'
import type { ModelConnection } from './modelConnections'

interface GraphrtCreditCardProps {
  connection: ModelConnection
  /** The wallet, null while it loads or when it could not be read. */
  balance: CreditBalance | null
  isBalanceLoading: boolean
  isMakingDefault: boolean
  isRemoving: boolean
  onSetUp: () => void
  onMakeDefault: () => void
  onRemove: () => void
}

/**
 * The Graphrt Credit card, first among the AI models: pay with credit instead of a key of your
 * own. Connected, it shows the balance and a Top up button; "Use by default" and "Remove" work
 * like on the key cards. Credit and own keys are separate choices: nothing here moves between them.
 */
export function GraphrtCreditCard({ connection, balance, isBalanceLoading, isMakingDefault, isRemoving, onSetUp, onMakeDefault, onRemove }: GraphrtCreditCardProps) {
  const t = messages().graphrtCredit
  const [topUpProblem, setTopUpProblem] = useState<string | null>(null)
  const isConnected = connection.state !== 'available'
  const balanceText = balance
    ? (balance.isTeamWallet ? t.cardConnectedTeam : t.cardConnectedPersonal)(formatCredits(balance.credits))
    : isBalanceLoading
      ? t.balanceLoading
      : t.balanceUnavailable
  const description = balance && !balance.canUse ? `${balanceText}. ${t.viewerCannotUse}` : balanceText
  const shown: ModelConnection = { ...connection, connectedDescription: description, connectedLabel: balance?.low ? t.lowBadge : connection.connectedLabel }

  async function topUp() {
    setTopUpProblem(null)
    try {
      await openGraphrtTopUpPage()
    } catch (error) {
      setTopUpProblem(describeError(error))
    }
  }

  const footer = isConnected ? (
    <>
      {connection.state === 'connected' && (
        <Button size="sm" variant="secondary" aria-label={messages().connections.useNameByDefault(connection.name)} onClick={onMakeDefault} disabled={isMakingDefault}>
          {isMakingDefault ? messages().connections.saving : messages().connections.useByDefault}
        </Button>
      )}
      {balance?.topUpUrl && (
        <Button size="sm" variant="secondary" onClick={() => void topUp()}>
          {t.topUp}
        </Button>
      )}
      <span className="ml-auto flex items-center gap-1">
        <Button size="sm" variant="ghost" aria-label={messages().connections.replaceKeyName(connection.name)} onClick={onSetUp}>
          {messages().connections.replaceKey}
        </Button>
        <Button size="sm" variant="ghost" aria-label={messages().connections.removeKeyName(connection.name)} onClick={onRemove} disabled={isRemoving} className="!text-danger hover:!bg-danger-tint">
          {isRemoving ? messages().connections.removing : messages().connections.remove}
        </Button>
      </span>
      {topUpProblem && <span className="basis-full text-[12px] text-danger">{topUpProblem}</span>}
    </>
  ) : undefined
  return <ConnectionCard connection={shown} onSetUp={onSetUp} footer={footer} />
}
