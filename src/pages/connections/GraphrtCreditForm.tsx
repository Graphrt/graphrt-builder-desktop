import { useId, useState, type FormEvent } from 'react'
import { connectGraphrtCredit, signInGraphrtCredit, type CreditBalance } from '@/api/graphrtCredit'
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
 * Popup of the Graphrt Credit card: sign in with the Graphrt account in the browser (the way for everyone). The backend asks
 * the router for the wallet first and turns Graphrt Credit on only when it is accepted. Pasting a token, and the router
 * address, are for people Graphrt gave one (a service or staging token), so they hide under "Advanced".
 */
export function GraphrtCreditForm({ isReplacing, onConnected, onCancel }: GraphrtCreditFormProps) {
  const t = messages().graphrtCredit
  const formId = useId()
  const [token, setToken] = useState('')
  const [routerUrl, setRouterUrl] = useState('')
  const [isConnecting, setIsConnecting] = useState(false)
  const [isSigningIn, setIsSigningIn] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  const canConnect = token.trim().length > 0 && !isConnecting && !isSigningIn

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

  async function handleSignIn() {
    if (isSigningIn || isConnecting) return
    setIsSigningIn(true)
    setProblem(null)
    try {
      await onConnected(await signInGraphrtCredit())
    } catch (error) {
      setProblem(t.couldNotSignIn(describeError(error)))
      setIsSigningIn(false)
    }
  }

  const footer = (
    <Button variant="ghost" onClick={onCancel}>
      {t.cancel}
    </Button>
  )

  return (
    <DeployDialog title={isReplacing ? t.signInTitle : t.connectTitle} onClose={onCancel} footer={footer} closeOnOverlayClick>
      <div className="flex flex-col gap-4">
        <p className="m-0 text-[13px] leading-normal text-muted">{t.signInHint}</p>
        <Button onClick={() => void handleSignIn()} disabled={isSigningIn || isConnecting}>
          {isSigningIn ? t.signingIn : t.signInButton}
        </Button>
        {isSigningIn && (
          <p role="status" className="m-0 text-[13px] text-muted">
            {t.signingInHint}
          </p>
        )}
        <details className="text-[13px] text-ink-2">
          <summary className="cursor-pointer">{t.advancedSummary}</summary>
          <form id={formId} onSubmit={(event) => void handleSubmit(event)} aria-label={t.connectTitle} className="flex flex-col gap-4 pt-3">
            <p className="m-0 text-[13px] leading-normal text-muted">{t.formHint}</p>
            <DialogField label={t.tokenLabel} hint={`${messages().connections.savedIn} ${getCredentialStoreName()}${messages().connections.neverShownAgain}`}>
              <input type="password" aria-label={t.tokenLabel} placeholder={t.tokenPlaceholder} value={token} autoComplete="off" onChange={(event) => setToken(event.target.value)} className={dialogInputClassNames} />
            </DialogField>
            <DialogField label={t.addressLabel} hint={t.addressHint}>
              <input type="url" aria-label={t.addressLabel} placeholder="https://" value={routerUrl} autoComplete="off" onChange={(event) => setRouterUrl(event.target.value)} className={dialogInputClassNames} />
            </DialogField>
            <div>
              <Button type="submit" variant="secondary" disabled={!canConnect}>
                {isConnecting ? t.connecting : t.connect}
              </Button>
            </div>
          </form>
        </details>
        {problem && <DialogError problems={[problem]} />}
      </div>
    </DeployDialog>
  )
}
