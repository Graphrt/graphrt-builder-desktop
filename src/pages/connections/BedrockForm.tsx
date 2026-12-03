import { useId, useState, type FormEvent } from 'react'
import { connectBedrock } from '@/api/credentials'
import type { BedrockProblem, BedrockSettings } from '@/api/types'
import { Button } from '@/components/ui'
import { describeError } from '@/lib/agentDisplay'
import { getCredentialStoreName } from '@/lib/platform'
import { DeployDialog } from '@/pages/deploy/DeployDialog'
import { messages } from '@/i18n'
import { DialogError, DialogField, dialogInputClassNames, dialogTextAreaClassNames } from './providerDialogParts'
import { parseDeploymentNames } from './AzureOpenAiForm'

/** Claude Haiku 4.5 and Sonnet 4.6 through their `us.` inference profiles (the backend's defaults). */
export const defaultBedrockModels = ['us.anthropic.claude-haiku-4-5-20251001-v1:0', 'us.anthropic.claude-sonnet-4-6']

/**
 * Words one problem Bedrock reported for people who run a business: what is wrong and what to
 * do, naming the model when it is about one.
 *
 * @param problem - From `connectBedrock` (BedrockProblem)
 * @returns One sentence (string)
 *
 * @example
 * describeBedrockProblem({ kind: 'key_rejected' }) // 'AWS did not accept this access key…'
 */
export function describeBedrockProblem(problem: BedrockProblem): string {
  const t = messages().connections.bedrockProblems
  switch (problem.kind) {
    case 'unreachable':
      return t.unreachable
    case 'key_rejected':
      return t.keyRejected
    case 'no_model_access':
      return t.noModelAccess(problem.model)
    case 'model_not_found':
      return t.modelNotFound(problem.model)
    case 'unexpected':
      return problem.model ? t.unexpectedFor(problem.model, problem.message) : t.unexpected(problem.message)
  }
}

interface BedrockFormProps {
  /** The saved connection when editing it (its secret stays unless a new one is pasted); null to connect. */
  saved: BedrockSettings | null
  /** Called after Bedrock answered for every model and the connection was saved. */
  onConnected: () => Promise<void>
  onCancel: () => void
}

/**
 * Popup for connecting (or editing) Amazon Bedrock on the AI models tab: AWS region, access
 * key ID, secret access key (kept in the OS credential store, never shown again) and the model
 * IDs. "Check and connect" asks every model one tiny question before anything is saved and
 * words each problem it finds inside the popup; the caller closes it once connected.
 */
export function BedrockForm({ saved, onConnected, onCancel }: BedrockFormProps) {
  const t = messages().connections
  const formId = useId()
  const [region, setRegion] = useState(saved?.region ?? 'us-east-1')
  const [accessKeyId, setAccessKeyId] = useState(saved?.accessKeyId ?? '')
  const [secret, setSecret] = useState('')
  const [modelText, setModelText] = useState((saved?.models ?? defaultBedrockModels).join('\n'))
  const [isChecking, setIsChecking] = useState(false)
  const [problems, setProblems] = useState<string[]>([])
  const models = parseDeploymentNames(modelText)
  const hasSecret = secret.trim().length > 0 || saved !== null
  const canConnect = region.trim().length > 0 && accessKeyId.trim().length > 0 && hasSecret && models.length > 0 && !isChecking

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    if (!canConnect) return
    setIsChecking(true)
    setProblems([])
    try {
      const check = await connectBedrock({
        region: region.trim(),
        accessKeyId: accessKeyId.trim(),
        secretAccessKey: secret.trim() || null,
        models,
      })
      if (check.ok) {
        await onConnected()
        return
      }
      setProblems(check.problems.map(describeBedrockProblem))
    } catch (connectError) {
      setProblems([describeError(connectError)])
    }
    setIsChecking(false)
  }

  const footer = (
    <>
      <Button variant="ghost" onClick={onCancel}>
        {t.cancel}
      </Button>
      <Button type="submit" form={formId} disabled={!canConnect}>
        {isChecking ? t.bedrockChecking : t.azureConnect}
      </Button>
    </>
  )

  return (
    <DeployDialog
      title={saved ? t.editProviderTitle('Amazon Bedrock') : t.connectProviderTitle('Amazon Bedrock')}
      onClose={onCancel}
      footer={footer}
      initialFocus="firstField"
      closeOnOverlayClick
    >
      <form id={formId} onSubmit={(event) => void handleSubmit(event)} aria-label={t.providernameKey('Amazon Bedrock')} className="flex flex-col gap-4">
        <p className="m-0 text-[13px] leading-normal text-muted">{t.bedrockFormHint}</p>
        <DialogField label={t.bedrockAccessKeyId}>
          <input type="text" value={accessKeyId} placeholder="AKIA…" autoComplete="off" spellCheck={false} onChange={(event) => setAccessKeyId(event.target.value)} className={dialogInputClassNames} />
        </DialogField>
        <DialogField label={t.bedrockSecretAccessKey} hint={`${t.savedIn} ${getCredentialStoreName()}${t.neverShownAgain}`}>
          <input
            type="password"
            value={secret}
            placeholder={saved ? t.azureKeepSavedKey : t.pasteYourApiKey}
            autoComplete="off"
            onChange={(event) => setSecret(event.target.value)}
            className={dialogInputClassNames}
          />
        </DialogField>
        <DialogField label={t.bedrockRegion}>
          <input type="text" value={region} placeholder="us-east-1" spellCheck={false} onChange={(event) => setRegion(event.target.value)} className={dialogInputClassNames} />
        </DialogField>
        <DialogField label={t.bedrockModels} hint={t.bedrockModelsHint}>
          <textarea value={modelText} rows={3} spellCheck={false} onChange={(event) => setModelText(event.target.value)} className={dialogTextAreaClassNames} />
        </DialogField>
        {problems.length > 0 && <DialogError problems={problems} />}
      </form>
    </DeployDialog>
  )
}
