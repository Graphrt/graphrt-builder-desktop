import { useState, type FormEvent } from 'react'
import { connectAzureOpenAi } from '@/api/credentials'
import type { AzureOpenAiSettings, AzureProblem } from '@/api/types'
import { Button } from '@/components/ui'
import { describeError } from '@/lib/agentDisplay'
import { getCredentialStoreName } from '@/lib/platform'
import { messages } from '@/i18n'

/**
 * Words one problem Azure reported for people who run a business: what is wrong and what to
 * do, naming the deployment when it is about one.
 *
 * @param problem - From `connectAzureOpenAi` (AzureProblem)
 * @returns One sentence (string)
 *
 * @example
 * describeAzureProblem({ kind: 'deployment_not_found', deployment: 'gpt-4o' }) // 'There is no deployment called "gpt-4o"…'
 */
export function describeAzureProblem(problem: AzureProblem): string {
  const t = messages().connections.azureProblems
  switch (problem.kind) {
    case 'endpoint_unreachable':
      return t.endpointUnreachable
    case 'not_azure_open_ai':
      return t.notAzureOpenAi
    case 'key_rejected':
      return t.keyRejected
    case 'deployment_not_found':
      return t.deploymentNotFound(problem.deployment)
    case 'not_a_chat_deployment':
      return t.notAChatDeployment(problem.deployment)
    case 'not_an_embedding_deployment':
      return t.notAnEmbeddingDeployment(problem.deployment)
    case 'unexpected':
      return problem.deployment ? t.unexpectedFor(problem.deployment, problem.status, problem.message) : t.unexpected(problem.status, problem.message)
  }
}

/**
 * Deployment names from the text area: one per line (commas work too), trimmed, each once.
 *
 * @param text - What was typed (string)
 * @returns The names in order (string[])
 *
 * @example
 * parseDeploymentNames('gpt-4o-prod\n o4-mini, gpt-4o-prod') // ['gpt-4o-prod', 'o4-mini']
 */
export function parseDeploymentNames(text: string): string[] {
  const names = text
    .split(/[\n,]/)
    .map((name) => name.trim())
    .filter((name) => name.length > 0)
  return [...new Set(names)]
}

interface AzureOpenAiFormProps {
  /** The saved connection when editing it (its key stays unless a new one is pasted); null to connect. */
  saved: AzureOpenAiSettings | null
  /** Called after Azure answered for everything and the connection was saved. */
  onConnected: () => Promise<void>
  onCancel: () => void
}

const inputClassNames = 'box-border h-9 rounded-[9px] border border-line-strong bg-surface px-3 text-[14px] text-ink outline-none focus:border-ink'

/**
 * Inline card for connecting Azure OpenAI on the AI models tab: endpoint, key (kept in the
 * OS credential store, never shown again), deployment names and, under Advanced, an optional
 * API version. "Check and connect" asks Azure before anything is saved and words each
 * problem it finds.
 */
export function AzureOpenAiForm({ saved, onConnected, onCancel }: AzureOpenAiFormProps) {
  const t = messages().connections
  const [endpoint, setEndpoint] = useState(saved?.endpoint ?? '')
  const [apiKey, setApiKey] = useState('')
  const [deploymentText, setDeploymentText] = useState(saved?.deployments.join('\n') ?? '')
  const [apiVersion, setApiVersion] = useState(saved?.apiVersion ?? '')
  const [embeddingDeployment, setEmbeddingDeployment] = useState(saved?.embeddingDeployment ?? '')
  const [isChecking, setIsChecking] = useState(false)
  const [problems, setProblems] = useState<string[]>([])
  const deployments = parseDeploymentNames(deploymentText)
  const hasKey = apiKey.trim().length > 0 || saved !== null
  const canConnect = endpoint.trim().length > 0 && hasKey && deployments.length > 0 && !isChecking

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    if (!canConnect) return
    setIsChecking(true)
    setProblems([])
    try {
      const check = await connectAzureOpenAi({
        endpoint: endpoint.trim(),
        apiKey: apiKey.trim() || null,
        deployments,
        apiVersion: apiVersion.trim() || null,
        embeddingDeployment: embeddingDeployment.trim() || null,
      })
      if (check.ok) {
        await onConnected()
        return
      }
      setProblems(check.problems.map(describeAzureProblem))
    } catch (connectError) {
      setProblems([describeError(connectError)])
    }
    setIsChecking(false)
  }

  return (
    <form
      onSubmit={handleSubmit}
      aria-label={t.providernameKey('Azure OpenAI')}
      className="flex h-full min-w-0 flex-col gap-2.5 rounded-[14px] border border-line-heavy bg-surface p-4 shadow-[0_2px_8px_rgba(0,0,0,0.06)]"
    >
      <div className="flex flex-col gap-0.5">
        <b className="text-[14px] font-semibold">Azure OpenAI</b>
        <span className="text-[12px] text-muted">{t.azureFormHint}</span>
      </div>
      <label className="flex flex-col gap-1 text-[12px] font-medium text-body">
        {t.azureEndpoint}
        <input type="url" value={endpoint} placeholder={t.azureEndpointPlaceholder} autoFocus onChange={(event) => setEndpoint(event.target.value)} className={inputClassNames} />
      </label>
      <label className="flex flex-col gap-1 text-[12px] font-medium text-body">
        {t.azureApiKey}
        <input
          type="password"
          value={apiKey}
          placeholder={saved ? t.azureKeepSavedKey : t.pasteYourApiKey}
          autoComplete="off"
          onChange={(event) => setApiKey(event.target.value)}
          className={inputClassNames}
        />
        <span className="font-normal text-muted">
          {t.savedIn} {getCredentialStoreName()}
          {t.neverShownAgain}
        </span>
      </label>
      <label className="flex flex-col gap-1 text-[12px] font-medium text-body">
        {t.azureDeployments}
        <textarea
          value={deploymentText}
          rows={3}
          placeholder={t.azureDeploymentsPlaceholder}
          onChange={(event) => setDeploymentText(event.target.value)}
          className="box-border rounded-[9px] border border-line-strong bg-surface px-3 py-2 font-mono text-[13px] text-ink outline-none focus:border-ink"
        />
        <span className="font-normal text-muted">{t.azureDeploymentsHint}</span>
      </label>
      <label className="flex flex-col gap-1 text-[12px] font-medium text-body">
        {t.azureEmbeddingDeployment}
        <input type="text" value={embeddingDeployment} placeholder="text-embedding-3-small" onChange={(event) => setEmbeddingDeployment(event.target.value)} className={inputClassNames} />
        <span className="font-normal text-muted">{t.azureEmbeddingDeploymentHint}</span>
      </label>
      <details className="text-[12px]" open={Boolean(saved?.apiVersion)}>
        <summary className="cursor-pointer text-muted">{t.azureAdvanced}</summary>
        <label className="mt-2 flex flex-col gap-1 font-medium text-body">
          {t.azureApiVersion}
          <input type="text" value={apiVersion} placeholder="preview" onChange={(event) => setApiVersion(event.target.value)} className={inputClassNames} />
          <span className="font-normal text-muted">{t.azureApiVersionHint}</span>
        </label>
      </details>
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
          {isChecking ? t.azureChecking : t.azureConnect}
        </Button>
      </div>
    </form>
  )
}
