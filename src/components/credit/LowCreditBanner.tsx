import type { CreditBalance } from '@/api/graphrtCredit'
import { formatCredits } from '@/lib/credit'
import { messages } from '@/i18n'
import { TopUpButton } from './TopUpDialog'

/** Whether the banner is due: the balance is low, or nothing is left, for someone who can spend it. */
export function isCreditLow(balance: CreditBalance | null): balance is CreditBalance {
  return balance !== null && balance.canUse && (balance.low || balance.credits <= 0)
}

/**
 * A short notice that the Graphrt credit is running out, with the way to top up. Shows nothing
 * while the balance is fine or Graphrt Credit is not connected. Choosing another model is a
 * separate, explicit choice (Connections > AI models): the banner never switches anything.
 */
export function LowCreditBanner({ balance, onBalanceChanged }: { balance: CreditBalance | null; onBalanceChanged?: () => void }) {
  const t = messages().graphrtCredit
  if (!isCreditLow(balance)) return null
  return (
    <div role="status" className="flex flex-wrap items-center gap-x-4 gap-y-2 rounded-[12px] border border-amber-line bg-amber-tint px-4 py-3 text-[13px] text-ink">
      <div className="flex min-w-0 flex-1 flex-col gap-0.5">
        <b className="font-semibold">{t.bannerTitle}</b>
        <span className="leading-normal text-body">{balance.credits > 0 ? t.bannerBody(formatCredits(balance.credits)) : t.bannerEmptyBody}</span>
      </div>
      {balance.canTopUp && <TopUpButton isTeamWallet={balance.isTeamWallet} onBalanceChanged={onBalanceChanged} />}
    </div>
  )
}
