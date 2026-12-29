import { useState } from 'react'
import { getHost } from '@/host'
import { useCanChange } from '@/hooks/useCanChange'
import { useReloadOnDefaultModelChange } from '@/hooks/useDefaultModel'
import { useStudioRole } from '@/hooks/useStudioRole'
import { describeError } from '@/lib/agentDisplay'
import { setDefaultModel } from '@/api/credentials'
import { getDefaultModelClosing, type ClosingModel, type ModelPrice } from '@/api/modelLifecycle'
import type { ModelProvider } from '@/api/types'
import { Button } from '@/components/ui'
import { useAsyncData } from '@/hooks/useAsyncData'
import { messages } from '@/i18n'
import { formatCurrency } from '@/i18n/format'
import { formatClosingDay, vendorName } from '@/lib/errorHelp'

/**
 * Notes about models their vendor shut down or will shut down soon (`src/api/modelLifecycle.ts`). The backend
 * compares the dates with today; these only show what it says.
 */

function formatUsd(amount: number): string {
  return formatCurrency(amount, 'USD', { minimumFractionDigits: 2, maximumFractionDigits: 3 })
}

function describePrice(model: string, price: ModelPrice | null): string {
  const t = messages().modelClosing
  return price ? t.price(model, formatUsd(price.input), formatUsd(price.output)) : t.priceUnknown(model)
}

/** What the listed model and its replacement cost, one line each. */
export function ClosingModelPrices({ closing }: { closing: ClosingModel }) {
  const t = messages().modelClosing
  const lines = closing.answeredBy === closing.replacement
    ? [describePrice(closing.replacement, closing.replacementPrice)]
    : [describePrice(closing.model, closing.price), describePrice(closing.replacement, closing.replacementPrice)]
  return (
    <div className="flex flex-col gap-0.5 text-[12.5px] text-body">
      <span>{t.pricesTitle}</span>
      <ul className="m-0 flex list-none flex-col gap-0.5 p-0">
        {lines.map((line) => (
          <li key={line}>{line}</li>
        ))}
      </ul>
    </div>
  )
}

/** The title of a listed model: shuts down on, shut down on, or answered by another model since. */
export function describeClosingTitle(closing: ClosingModel): string {
  const t = messages().modelClosing
  const vendor = vendorName(closing.provider)
  const day = formatClosingDay(closing.closes)
  if (closing.answeredBy && closing.closed) return t.defaultAnsweredTitle(vendor, closing.model, closing.answeredBy, day)
  return closing.closed ? t.defaultClosedTitle(vendor, closing.model, day) : t.defaultClosesTitle(vendor, closing.model, day)
}

/** The amber box every note of this kind sits in. */
export function ClosingNoticeBox({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <section role="status" aria-label={title} className="flex flex-col items-start gap-2 rounded-[14px] border border-amber-line bg-amber-tint px-4 py-3">
      <span className="font-semibold text-amber-deep">{title}</span>
      {children}
    </section>
  )
}

interface DefaultModelClosingNoticeProps {
  /** Where it is shown: Connections says what the builder does after the day, the builder says what this build uses. */
  place: 'connections' | 'builder'
  /** After the switch (Connections reloads the default it shows). */
  onSwitched?: () => void
}

/**
 * The saved default model is on the list: when its vendor shuts it down (or did), what the builder uses after
 * that day, both prices and one click to switch the default to the suggested model. Nothing otherwise.
 */
export function DefaultModelClosingNotice({ place, onSwitched }: DefaultModelClosingNoticeProps) {
  const closingState = useAsyncData(getDefaultModelClosing, [])
  // The model picker on the same screen and this note show the same default, whichever changed it.
  useReloadOnDefaultModelChange(closingState.reload)
  // The default model is the owner's in Graphrt Studio; on this computer a person who may only look cannot change it.
  const { canChange } = useCanChange()
  const studioRole = useStudioRole()
  const maySwitch = getHost().kind === 'web' ? studioRole === 'owner' : canChange
  const [isSwitching, setIsSwitching] = useState(false)
  const [switchError, setSwitchError] = useState<string | null>(null)
  const closing = closingState.data
  if (!closing) return null
  const t = messages().modelClosing

  async function switchDefault(current: ClosingModel) {
    setIsSwitching(true)
    setSwitchError(null)
    try {
      await setDefaultModel({ provider: current.provider as ModelProvider, name: current.replacement })
      await closingState.reload()
      onSwitched?.()
    } catch (error) {
      setSwitchError(t.couldNotSwitch(describeError(error)))
    } finally {
      setIsSwitching(false)
    }
  }

  const body = closing.answeredBy
    ? t.defaultAnswered(closing.model, closing.answeredBy)
    : closing.closed
      ? place === 'builder'
        ? t.builderUsesReplacement(closing.model, closing.replacement)
        : t.defaultAfter(closing.model, closing.replacement)
      : t.defaultBefore(closing.model, closing.replacement)
  return (
    <ClosingNoticeBox title={describeClosingTitle(closing)}>
      <span className="leading-normal text-body">{body}</span>
      <ClosingModelPrices closing={closing} />
      {maySwitch ? (
        <Button size="sm" variant="primary" onClick={() => void switchDefault(closing)} disabled={isSwitching}>
          {isSwitching ? t.switching : t.switchTo(closing.replacement)}
        </Button>
      ) : (
        <span className="text-[13px] text-body">{t.askOwner}</span>
      )}
      {switchError && (
        <p role="alert" className="m-0 text-[13px] text-danger">
          {switchError}
        </p>
      )}
    </ClosingNoticeBox>
  )
}
