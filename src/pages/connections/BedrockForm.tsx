import { useState, type FormEvent } from 'react'
import { connectBedrock } from '@/api/credentials'
import type { BedrockProblem, BedrockSettings } from '@/api/types'
import { Button } from '@/components/ui'
import { describeError } from '@/lib/agentDisplay'
import { getCredentialStoreName } from '@/lib/platform'
import { messages } from '@/i18n'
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

const inputClassNames = 'box-border h-9 rounded-[9px] border border-line-strong bg-surface px-3 text-[14px] text-ink outline-none focus:border-ink'

/**
 * Inline card for connecting Amazon Bedrock on the AI models tab: AWS region, access key ID,
 * secret access key (kept in the OS credential store, never shown again) and the model IDs.
 * "Check and connect" asks every model one tiny question before anything is saved and words
 * each problem it finds.
 */
export function BedrockForm({ saved, onConnected, onCancel }: BedrockFormProps) {
  const t = messages().connections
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

  return (
    <form
      onSubmit={handleSubmit}
      aria-label={t.providernameKey('Amazon Bedrock')}
      className="flex h-full min-w-0 flex-col gap-2.5 rounded-[14px] border border-line-heavy bg-surface p-4 shadow-[0_2px_8px_rgba(0,0,0,0.06)]"
    >
      <div className="flex flex-col gap-0.5">
        <b className="text-[14px] font-semibold">Amazon Bedrock</b>
        <span className="text-[12px] text-muted">{t.bedrockFormHint}</span>
      </div>
      <label className="flex flex-col gap-1 text-[12px] font-medium text-body">
        {t.bedrockRegion}
        <input type="text" value={region} placeholder="us-east-1" onChange={(event) => setRegion(event.target.value)} className={inputClassNames} />
      </label>
      <label className="flex flex-col gap-1 text-[12px] font-medium text-body">
        {t.bedrockAccessKeyId}
        <input
          type="text"
          value={accessKeyId}
          placeholder="AKIA…"
          autoFocus
          autoComplete="off"
          onChange={(event) => setAccessKeyId(event.target.value)}
          className={inputClassNames}
        />
      </label>
      <label className="flex flex-col gap-1 text-[12px] font-medium text-body">
        {t.bedrockSecretAccessKey}
        <input
          type="password"
          value={secret}
          placeholder={saved ? t.azureKeepSavedKey : t.pasteYourApiKey}
          autoComplete="off"
          onChange={(event) => setSecret(event.target.value)}
          className={inputClassNames}
        />
        <span className="font-normal text-muted">
          {t.savedIn} {getCredentialStoreName()}
          {t.neverShownAgain}
        </span>
      </label>
      <label className="flex flex-col gap-1 text-[12px] font-medium text-body">
        {t.bedrockModels}
        <textarea
          value={modelText}
          rows={3}
          onChange={(event) => setModelText(event.target.value)}
          className="box-border rounded-[9px] border border-line-strong bg-surface px-3 py-2 font-mono text-[13px] text-ink outline-none focus:border-ink"
        />
        <span className="font-normal text-muted">{t.bedrockModelsHint}</span>
      </label>
      {problems.length > 0 && (
        <ul role="alert" className="m-0 flex list-none flex-col gap-1 p-0 text-[13px] leading-normal text-danger">
          {problems.map((problem) => (
            <li key={problem}>{problem}</li>
          ))}
        </ul>
      )}
      <div className="mt-auto flex justify-end gap-2 border-t border-chip pt-3">
        <Button variant="ghost" size="sm" onClick={onCancel}>
          {t.cancel}
        </Button>
        <Button type="submit" size="sm" disabled={!canConnect}>
          {isChecking ? t.bedrockChecking : t.azureConnect}
        </Button>
      </div>
    </form>
  )
}
