import { useId, useState, type FormEvent } from 'react'
import { connectGraphrtCredit, type CreditBalance } from '@/api/graphrtCredit'
import { Button } from '@/components/ui'
import { getCredentialStoreName } from '@/lib/platform'
import { describeError } from '@/lib/agentDisplay'
import { DeployDialog } from '@/pages/deploy/DeployDialog'
import { messages } from '@/i18n'
import { DialogError, DialogField, dialogInputClassNames } from './providerDialogParts'

interface GraphrtCreditFormProps {
  /** True when a token is stored already, so the form replaces it. */
  isReplacing: boolean
  /** The router accepted the token and it is saved. */
  onConnected: (balance: CreditBalance | null) => Promise<void> | void
  onCancel: () => void
}

/**
 * Popup of the Graphrt Credit card: paste the Graphrt token. The backend asks the router for the
 * wallet first and saves the token only when it is accepted; the router address is only for
 * people Graphrt gave one (a staging router), so it hides under a summary.
 */
export function GraphrtCreditForm({ isReplacing, onConnected, onCancel }: GraphrtCreditFormProps) {
  const t = messages().graphrtCredit
  const formId = useId()
  const [token, setToken] = useState('')
  const [routerUrl, setRouterUrl] = useState('')
  const [isConnecting, setIsConnecting] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  const canConnect = token.trim().length > 0 && !isConnecting

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    if (!canConnect) return
    setIsConnecting(true)
    setProblem(null)
    try {
      const balance = await connectGraphrtCredit(token.trim(), routerUrl.trim() || null)
      await onConnected(balance)
    } catch (error) {
      setProblem(t.couldNotConnect(describeError(error)))
      setIsConnecting(false)
    }
  }

  const footer = (
    <>
      <Button variant="ghost" onClick={onCancel}>
        {t.cancel}
      </Button>
      <Button type="submit" form={formId} disabled={!canConnect}>
        {isConnecting ? t.connecting : t.connect}
      </Button>
    </>
  )

  return (
    <DeployDialog title={isReplacing ? t.replaceTitle : t.connectTitle} onClose={onCancel} footer={footer} initialFocus="firstField" closeOnOverlayClick>
      <form id={formId} onSubmit={(event) => void handleSubmit(event)} aria-label={t.connectTitle} className="flex flex-col gap-4">
        <p className="m-0 text-[13px] leading-normal text-muted">{t.formHint}</p>
        <DialogField label={t.tokenLabel} hint={`${messages().connections.savedIn} ${getCredentialStoreName()}${messages().connections.neverShownAgain}`}>
          <input type="password" aria-label={t.tokenLabel} placeholder={t.tokenPlaceholder} value={token} autoComplete="off" onChange={(event) => setToken(event.target.value)} className={dialogInputClassNames} />
        </DialogField>
        <details className="text-[13px] text-ink-2">
          <summary className="cursor-pointer">{t.addressSummary}</summary>
          <div className="pt-3">
            <DialogField label={t.addressLabel} hint={t.addressHint}>
              <input type="url" aria-label={t.addressLabel} placeholder="https://" value={routerUrl} autoComplete="off" onChange={(event) => setRouterUrl(event.target.value)} className={dialogInputClassNames} />
            </DialogField>
          </div>
        </details>
        {problem && <DialogError problems={[problem]} />}
      </form>
    </DeployDialog>
  )
}
