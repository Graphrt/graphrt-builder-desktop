import { useEffect, useState } from 'react'
import { useNavigate } from 'react-router-dom'
import { onCreditRefusal, type CreditRequiredDetails } from '@/api/client'
import { confirmGraphrtCreditStep } from '@/api/graphrtCredit'
import { Button } from '@/components/ui'
import { DeployDialog } from '@/pages/deploy/DeployDialog'
import { describeError } from '@/lib/agentDisplay'
import { connectionsTabPath } from '@/routes'
import { TopUpDialog } from './TopUpDialog'
import { messages } from '@/i18n'

interface CreditRefusalDialogProps {
  refusal: CreditRequiredDetails
  onClose: () => void
}

/**
 * What Graphrt Credit refused, in plain words, with the way out the person chooses:
 * - not enough credit: top up, or use their own AI key (opens Connections; nothing is switched here);
 * - an expensive step to confirm: go on once, or cancel.
 * The router's own text (the estimate and the balance) is shown under it.
 */
export function CreditRefusalDialog({ refusal, onClose }: CreditRefusalDialogProps) {
  const t = messages().graphrtCredit
  const navigate = useNavigate()
  const [problem, setProblem] = useState<string | null>(null)
  const [isConfirmed, setIsConfirmed] = useState(false)
  const [isWorking, setIsWorking] = useState(false)
  const [isTopUp, setIsTopUp] = useState(false)
  const isConfirmation = refusal.reason === 'confirm_required'
  const isMemberCap = refusal.reason === 'member_cap_exceeded'

  async function run(action: () => Promise<void>, failure: (reason: string) => string) {
    setIsWorking(true)
    setProblem(null)
    try {
      await action()
    } catch (error) {
      setProblem(failure(describeError(error)))
    } finally {
      setIsWorking(false)
    }
  }

  const footer = isConfirmation ? (
    <>
      <Button variant="ghost" onClick={onClose}>
        {isConfirmed ? t.close : t.cancel}
      </Button>
      {!isConfirmed && (
        <Button disabled={isWorking} onClick={() => void run(async () => { await confirmGraphrtCreditStep(refusal.confirmToken ?? null); setIsConfirmed(true) }, t.couldNotConfirm)}>
          {t.confirmContinue}
        </Button>
      )}
    </>
  ) : (
    <>
      <Button variant="ghost" onClick={onClose}>
        {t.close}
      </Button>
      <Button
        variant="secondary"
        onClick={() => {
          onClose()
          navigate(connectionsTabPath('models'))
        }}
      >
        {t.useOwnKey}
      </Button>
      {!isMemberCap && (
        <Button disabled={isWorking} onClick={() => setIsTopUp(true)}>
          {t.topUp}
        </Button>
      )}
    </>
  )

  // The top up takes the dialog's place: one popup at a time.
  if (isTopUp) return <TopUpDialog isTeamWallet={false} onClose={onClose} />
  return (
    <DeployDialog title={isConfirmation ? t.confirmTitle : isMemberCap ? t.memberCapTitle : t.insufficientTitle} onClose={onClose} footer={footer}>
      <div className="flex flex-col gap-3 text-[14px] leading-normal text-body">
        <p className="m-0">{isConfirmed ? t.confirmDone : isConfirmation ? t.confirmBody : isMemberCap ? t.memberCapBody : t.insufficientBody}</p>
        {!isConfirmation && <p className="m-0 text-[13px] text-muted">{t.useOwnKeyHint}</p>}
        {refusal.detail && (
          <p className="m-0 break-words rounded-[10px] bg-canvas px-3 py-2 text-[13px] text-ink-2">
            <b className="font-semibold">{t.routerSays}</b> {refusal.detail}
          </p>
        )}
        {problem && (
          <p role="alert" className="m-0 text-[13px] text-danger">
            {problem}
          </p>
        )}
      </div>
    </DeployDialog>
  )
}

/** Mounted once under the router: shows the dialog whenever a call through Graphrt Credit was refused. */
export function CreditRefusalHost() {
  const [refusal, setRefusal] = useState<CreditRequiredDetails | null>(null)
  useEffect(() => onCreditRefusal(setRefusal), [])
  return refusal ? <CreditRefusalDialog refusal={refusal} onClose={() => setRefusal(null)} /> : null
}
