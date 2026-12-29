import { useCallback, useEffect, useId, useRef, useState, type FormEvent } from 'react'
import { getGraphrtCreditBalance, MIN_TOP_UP_IDR, startGraphrtTopUp, type TopUpOutcome } from '@/api/graphrtCredit'
import { Button } from '@/components/ui'
import { DialogError, DialogField, dialogInputClassNames } from '@/pages/connections/providerDialogParts'
import { DeployDialog } from '@/pages/deploy/DeployDialog'
import { describeError } from '@/lib/agentDisplay'
import { formatCredits } from '@/lib/credit'
import { pageOpensPaymentPage } from './paymentPage'
import { messages } from '@/i18n'

const PRESETS = [50_000, 100_000, 250_000, 500_000]
/** How often the balance is checked while the payment page is open, and for how long. */
const POLL_EVERY_MS = 5_000
const POLL_FOR_MS = 180_000

interface TopUpDialogProps {
  /** The wallet is the team's: only its owner may top it up. */
  isTeamWallet: boolean
  onClose: () => void
  /** The balance went up (the payment arrived): screens that show it reload it. */
  onBalanceChanged?: () => void
}

type Step = { kind: 'form' } | { kind: 'waiting'; baseline: number | null; pageUrl: string | null } | { kind: 'paid'; credits: number }

/** "42 seconds" / "3 minutes": when the router says to try again. */
function waitText(seconds: number): string {
  const t = messages().graphrtCredit
  return seconds <= 90 ? t.waitSeconds(Math.max(1, seconds)) : t.waitMinutes(Math.ceil(seconds / 60))
}

/** What the router could not do, in plain words (it is never shown as a raw error). */
function reasonFor(outcome: Exclude<TopUpOutcome, { status: 'opened' }>): string {
  const t = messages().graphrtCredit
  switch (outcome.status) {
    case 'unavailable':
      return t.topUpUnavailable
    case 'not_owner':
      return t.topUpNotOwner
    case 'amount_too_low':
      return t.topUpMinimum(formatCredits(outcome.minimumIdr))
    case 'sign_in_needed':
      return t.topUpSignInNeeded
    case 'account_needed':
      return t.topUpAccountNeeded
    case 'amount_out_of_range':
      return t.topUpAmountOutOfRange
    case 'gateway_rejected':
      return t.topUpGatewayRejected
    case 'try_again':
      return t.topUpTryAgain
    case 'busy':
      return outcome.retryAfterSecs === null ? t.topUpBusy : t.topUpBusyIn(waitText(outcome.retryAfterSecs))
  }
}

/**
 * Top up of the Graphrt Credit wallet: pick an amount, the app asks the router for a payment session and opens the page
 * it returns in the browser, then the balance is checked now and then (and when the person comes back to the app)
 * until the payment shows. No payment address is kept in the app.
 */
export function TopUpDialog({ isTeamWallet, onClose, onBalanceChanged }: TopUpDialogProps) {
  const t = messages().graphrtCredit
  const formId = useId()
  const [amount, setAmount] = useState(String(PRESETS[1]))
  const [step, setStep] = useState<Step>({ kind: 'form' })
  const [isStarting, setIsStarting] = useState(false)
  const [isChecking, setIsChecking] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  const [note, setNote] = useState<string | null>(null)
  const changed = useRef(onBalanceChanged)
  changed.current = onBalanceChanged
  const amountIdr = Number(amount)
  const isAmountValid = Number.isInteger(amountIdr) && amountIdr >= MIN_TOP_UP_IDR

  const waitingFor = step.kind === 'waiting' ? step.baseline : null
  const isWaiting = step.kind === 'waiting'
  /** Reads the balance; true when it went up since the page was opened. */
  const check = useCallback(
    async (quiet: boolean): Promise<boolean> => {
      if (!quiet) setIsChecking(true)
      try {
        const balance = await getGraphrtCreditBalance()
        if (balance && waitingFor !== null && balance.credits > waitingFor) {
          setStep({ kind: 'paid', credits: balance.credits })
          setNote(null)
          changed.current?.()
          return true
        }
        if (!quiet) setNote(t.topUpNotYet)
      } catch (error) {
        if (!quiet) setProblem(describeError(error))
      } finally {
        if (!quiet) setIsChecking(false)
      }
      return false
    },
    [waitingFor, t],
  )

  useEffect(() => {
    if (!isWaiting) return
    const startedAt = Date.now()
    const timer = window.setInterval(() => {
      if (Date.now() - startedAt > POLL_FOR_MS) window.clearInterval(timer)
      else void check(true)
    }, POLL_EVERY_MS)
    // Coming back from the browser: look right away.
    const onFocus = () => void check(true)
    window.addEventListener('focus', onFocus)
    return () => {
      window.clearInterval(timer)
      window.removeEventListener('focus', onFocus)
    }
  }, [isWaiting, check])

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    if (!isAmountValid || isStarting) return
    setIsStarting(true)
    setProblem(null)
    try {
      const baseline = await getGraphrtCreditBalance().then((balance) => balance?.credits ?? null, () => null)
      const outcome = await startGraphrtTopUp(amountIdr)
      if (outcome.status === 'opened') {
        // In Graphrt Studio the server cannot open a browser for the person: this page does, and keeps the link
        // in case a pop up blocker stops it.
        const pageUrl = pageOpensPaymentPage() && outcome.paymentUrl.startsWith('https://') ? outcome.paymentUrl : null
        if (pageUrl) window.open(pageUrl, '_blank', 'noopener,noreferrer')
        setStep({ kind: 'waiting', baseline, pageUrl })
      }
      else setProblem(reasonFor(outcome))
    } catch (error) {
      setProblem(t.topUpFailed(describeError(error)))
    } finally {
      setIsStarting(false)
    }
  }

  const title = isTeamWallet ? t.topUpTeamTitle : t.topUpTitle
  const footer =
    step.kind === 'form' ? (
      <>
        <Button variant="ghost" onClick={onClose}>
          {t.cancel}
        </Button>
        <Button type="submit" form={formId} disabled={!isAmountValid || isStarting}>
          {isStarting ? t.topUpOpening : t.topUpContinue}
        </Button>
      </>
    ) : step.kind === 'waiting' ? (
      <>
        <Button variant="ghost" onClick={onClose}>
          {t.close}
        </Button>
        <Button variant="secondary" disabled={isChecking} onClick={() => void check(false)}>
          {isChecking ? t.topUpChecking : t.topUpCheck}
        </Button>
      </>
    ) : (
      <Button onClick={onClose}>{t.close}</Button>
    )

  return (
    <DeployDialog title={title} onClose={onClose} footer={footer} initialFocus="firstField" closeOnOverlayClick={step.kind !== 'waiting'}>
      {step.kind === 'form' && (
        <form id={formId} aria-label={title} onSubmit={(event) => void handleSubmit(event)} className="flex flex-col gap-4">
          <p className="m-0 text-[13px] leading-normal text-muted">{t.topUpHint}</p>
          <div role="group" aria-label={t.topUpQuickAmounts} className="flex flex-wrap gap-2">
            {PRESETS.map((preset) => (
              <Button key={preset} type="button" size="sm" variant={amountIdr === preset ? 'primary' : 'secondary'} aria-pressed={amountIdr === preset} onClick={() => setAmount(String(preset))}>
                {formatCredits(preset)}
              </Button>
            ))}
          </div>
          <DialogField label={t.topUpAmountLabel} hint={t.topUpMinimum(formatCredits(MIN_TOP_UP_IDR))}>
            <input type="number" inputMode="numeric" min={MIN_TOP_UP_IDR} step={1000} aria-label={t.topUpAmountLabel} value={amount} onChange={(event) => setAmount(event.target.value)} className={dialogInputClassNames} />
          </DialogField>
          {/* Before the payment page: what arrives, and that only QRIS costs exactly that. No fee figure, it can change. */}
          {isAmountValid && <p className="m-0 text-[13px] leading-normal text-body">{t.topUpFeeNote(formatCredits(amountIdr))}</p>}
          {problem && <DialogError problems={[problem]} />}
        </form>
      )}
      {step.kind === 'waiting' && (
        <div className="flex flex-col gap-3 text-[14px] leading-normal text-body" role="status">
          <p className="m-0">{t.topUpWaiting}</p>
          {step.pageUrl && (
            <a href={step.pageUrl} target="_blank" rel="noopener noreferrer" className="w-fit font-medium">
              {t.topUpOpenPage}
            </a>
          )}
          {note && <p className="m-0 text-[13px] text-muted">{note}</p>}
          {problem && <DialogError problems={[problem]} />}
        </div>
      )}
      {step.kind === 'paid' && (
        <p role="status" className="m-0 text-[14px] leading-normal text-body">
          {t.topUpPaid(formatCredits(step.credits))}
        </p>
      )}
    </DeployDialog>
  )
}

interface TopUpButtonProps {
  isTeamWallet: boolean
  onBalanceChanged?: () => void
}

/** The "Top up" button of the card and the low-credit banner: opens the dialog, which asks the router for the payment page. */
export function TopUpButton({ isTeamWallet, onBalanceChanged }: TopUpButtonProps) {
  const [isOpen, setIsOpen] = useState(false)
  return (
    <>
      <Button size="sm" variant="secondary" onClick={() => setIsOpen(true)}>
        {messages().graphrtCredit.topUp}
      </Button>
      {isOpen && <TopUpDialog isTeamWallet={isTeamWallet} onClose={() => setIsOpen(false)} onBalanceChanged={onBalanceChanged} />}
    </>
  )
}
