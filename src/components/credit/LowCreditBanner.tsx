import { useState } from 'react'
import { openGraphrtTopUpPage, type CreditBalance } from '@/api/graphrtCredit'
import { Button } from '@/components/ui'
import { describeError } from '@/lib/agentDisplay'
import { formatCredits } from '@/lib/credit'
import { messages } from '@/i18n'

/** Whether the banner is due: the balance is low, or nothing is left, for someone who can spend it. */
export function isCreditLow(balance: CreditBalance | null): balance is CreditBalance {
  return balance !== null && balance.canUse && (balance.low || balance.credits <= 0)
}

/**
 * A short notice that the Graphrt credit is running out, with the way to top up. Shows nothing
 * while the balance is fine or Graphrt Credit is not connected. Choosing another model is a
 * separate, explicit choice (Connections > AI models): the banner never switches anything.
 */
export function LowCreditBanner({ balance }: { balance: CreditBalance | null }) {
  const t = messages().graphrtCredit
  const [problem, setProblem] = useState<string | null>(null)
  if (!isCreditLow(balance)) return null
  async function topUp() {
    setProblem(null)
    try {
      await openGraphrtTopUpPage()
    } catch (error) {
      setProblem(describeError(error))
    }
  }
  return (
    <div role="status" className="flex flex-wrap items-center gap-x-4 gap-y-2 rounded-[12px] border border-amber-line bg-amber-tint px-4 py-3 text-[13px] text-ink">
      <div className="flex min-w-0 flex-1 flex-col gap-0.5">
        <b className="font-semibold">{t.bannerTitle}</b>
        <span className="leading-normal text-body">{balance.credits > 0 ? t.bannerBody(formatCredits(balance.credits)) : t.bannerEmptyBody}</span>
        {problem && <span className="text-danger">{problem}</span>}
      </div>
      {balance.topUpUrl && (
        <Button size="sm" onClick={() => void topUp()}>
          {t.topUp}
        </Button>
      )}
    </div>
  )
}
