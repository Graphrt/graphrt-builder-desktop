import { useId, useState, type FormEvent } from 'react'
import { connectAzureOpenAi } from '@/api/credentials'
import type { AzureOpenAiSettings, AzureProblem } from '@/api/types'
import { Button } from '@/components/ui'
import { describeError } from '@/lib/agentDisplay'
import { getCredentialStoreName } from '@/lib/platform'
import { DeployDialog, DevelopersDetails } from '@/pages/deploy/DeployDialog'
import { messages } from '@/i18n'
import { DialogError, DialogField, dialogInputClassNames, dialogTextAreaClassNames } from './providerDialogParts'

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

/**
 * Popup for connecting (or editing) Azure OpenAI on the AI models tab: endpoint, key (kept in
 * the OS credential store, never shown again), deployment names, an optional embedding
 * deployment and, under Advanced, an optional API version. "Check and connect" asks Azure
 * before anything is saved and words each problem it finds inside the popup; the caller
 * closes it once connected.
 */
export function AzureOpenAiForm({ saved, onConnected, onCancel }: AzureOpenAiFormProps) {
  const t = messages().connections
  const formId = useId()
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

  const footer = (
    <>
      <Button variant="ghost" onClick={onCancel}>
        {t.cancel}
      </Button>
      <Button type="submit" form={formId} disabled={!canConnect}>
        {isChecking ? t.azureChecking : t.azureConnect}
      </Button>
    </>
  )

  return (
    <DeployDialog
      title={saved ? t.editProviderTitle('Azure OpenAI') : t.connectProviderTitle('Azure OpenAI')}
      onClose={onCancel}
      footer={footer}
      initialFocus="firstField"
      closeOnOverlayClick
    >
      <form id={formId} onSubmit={(event) => void handleSubmit(event)} aria-label={t.providernameKey('Azure OpenAI')} className="flex flex-col gap-4">
        <p className="m-0 text-[13px] leading-normal text-muted">{t.azureFormHint}</p>
        <DialogField label={t.azureEndpoint}>
          <input type="url" value={endpoint} placeholder={t.azureEndpointPlaceholder} spellCheck={false} onChange={(event) => setEndpoint(event.target.value)} className={dialogInputClassNames} />
        </DialogField>
        <DialogField label={t.azureApiKey} hint={`${t.savedIn} ${getCredentialStoreName()}${t.neverShownAgain}`}>
          <input
            type="password"
            value={apiKey}
            placeholder={saved ? t.azureKeepSavedKey : t.pasteYourApiKey}
            autoComplete="off"
            onChange={(event) => setApiKey(event.target.value)}
            className={dialogInputClassNames}
          />
        </DialogField>
        <DialogField label={t.azureDeployments} hint={t.azureDeploymentsHint}>
          <textarea value={deploymentText} rows={3} placeholder={t.azureDeploymentsPlaceholder} spellCheck={false} onChange={(event) => setDeploymentText(event.target.value)} className={dialogTextAreaClassNames} />
        </DialogField>
        <DialogField label={t.azureEmbeddingDeployment} hint={t.azureEmbeddingDeploymentHint}>
          <input type="text" value={embeddingDeployment} placeholder="text-embedding-3-small" spellCheck={false} onChange={(event) => setEmbeddingDeployment(event.target.value)} className={dialogInputClassNames} />
        </DialogField>
        <DevelopersDetails summary={t.azureAdvanced} open={Boolean(saved?.apiVersion)}>
          <DialogField label={t.azureApiVersion} hint={t.azureApiVersionHint}>
            <input type="text" value={apiVersion} placeholder="preview" spellCheck={false} onChange={(event) => setApiVersion(event.target.value)} className={dialogInputClassNames} />
          </DialogField>
        </DevelopersDetails>
        {problems.length > 0 && <DialogError problems={problems} />}
      </form>
    </DeployDialog>
  )
}
