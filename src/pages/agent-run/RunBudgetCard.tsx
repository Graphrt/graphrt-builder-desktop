import type { RunBudget } from '@/api/runSummaryTypes'
import { joinClassNames } from '@/components/ui'
import { useT } from '@/i18n'
import { formatTokens, formatUsd } from '@/pages/agent-builder/abilities/abilitiesDisplay'

type BudgetTexts = ReturnType<typeof useT>['abilities']['budget']

/**
 * The money line. A run on a model without a known price never shows a price: the part of the models with one is
 * said to be a part, next to the models whose price is not known.
 */
function describeMoney(budget: RunBudget, t: BudgetTexts): string {
  const { limit } = budget
  if (budget.estimatedCostMicros !== null) {
    return limit.maxCostMicros === null ? t.money(formatUsd(budget.estimatedCostMicros)) : t.moneyOfLimit(formatUsd(budget.estimatedCostMicros), formatUsd(limit.maxCostMicros))
  }
  // Older summaries have neither field.
  const unpriced = budget.unpricedModels ?? []
  const priced = budget.pricedCostMicros ?? 0
  if (unpriced.length === 0) return t.moneyUnknown
  const models = unpriced.join(', ')
  if (priced === 0) return t.moneyUnknownFor(models)
  return limit.maxCostMicros === null ? t.moneyPartly(formatUsd(priced), models) : t.moneyPartlyOfLimit(formatUsd(priced), formatUsd(limit.maxCostMicros), models)
}

/** The lines of the spending card: tokens, money, and whether the limit stopped the run. */
export function describeRunBudget(budget: RunBudget, t: BudgetTexts): string[] {
  const { limit } = budget
  const tokens = limit.maxTotalTokens === null ? t.tokens(formatTokens(budget.tokensUsed)) : t.tokensOfLimit(formatTokens(budget.tokensUsed), formatTokens(limit.maxTotalTokens))
  const money = describeMoney(budget, t)
  const hasLimit = limit.maxCostMicros !== null || limit.maxTotalTokens !== null
  return [tokens, money, hasLimit ? null : t.noLimit].filter((line): line is string => line !== null)
}

/**
 * "Spending" on the Run result: what the run used (helpers included) against the agent's
 * spending limit, and a warning when the limit stopped it. Nothing for a run that used no
 * model and has no limit.
 */
export function RunBudgetCard({ budget, isUnavailable = false }: { budget: RunBudget | null; isUnavailable?: boolean }) {
  const t = useT().abilities.budget
  if (isUnavailable) return <p className="m-0 text-[13px] text-muted">{t.unavailable}</p>
  if (!budget) return null
  const hasLimit = budget.limit.maxCostMicros !== null || budget.limit.maxTotalTokens !== null
  if (budget.tokensUsed === 0 && !hasLimit) return null
  return (
    <section aria-label={t.title} className={joinClassNames('flex min-w-0 flex-wrap items-center gap-x-4 gap-y-1 rounded-xl border bg-surface px-3.5 py-3', budget.limitReached ? 'border-amber-line-2' : 'border-line')}>
      <span className="text-[12px] font-medium text-muted">{t.title}</span>
      {describeRunBudget(budget, t).map((line) => (
        <span key={line} className="min-w-0 truncate text-[14px] text-ink" title={line}>
          {line}
        </span>
      ))}
      {budget.limitReached && (
        <span role="status" className="basis-full text-[13px] font-semibold text-amber-deep">
          {t.limitReached}
        </span>
      )}
    </section>
  )
}
