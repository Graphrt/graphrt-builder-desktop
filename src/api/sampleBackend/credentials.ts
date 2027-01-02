import modelLifecycle from '@/lib/modelLifecycle.json'
import { BackendError } from '../client'
import type { NewWorkflowSecret, WorkflowSecretOverview } from '../connectionTypes'
import type { ProviderModels } from '../modelCatalogTypes'
import type { AvailableModel } from '../modelCatalogTypes'
import type {
  Agent,
  AzureCheck,
  AzureOpenAiInput,
  AzureOpenAiSettings,
  BedrockCheck,
  BedrockInput,
  BedrockSettings,
  OllamaCheck,
  InstallableModelProvider,
  LocalCliCheckResult,
  LocalCliProvider,
  LocalCliStatus,
  ModelChoice,
  ModelProvider,
  ProviderStatus,
  WelcomeChoice,
  WorkflowSecretStatus,
} from '../types'
import { readSampleMcpServers } from './mcpServers'
import { readStoredAgent } from './sampleAgentStore'
import { requireText, respondWith } from './sampleResponse'
import { isLocalCliProvider, localCliProviders, localCliShortNames } from '@/lib/settings'

/**
 * Sample provider keys for the browser preview and tests. Only whether a key is set
 * is remembered (in module memory); the key text itself is dropped, just as the
 * keychain-backed store never hands keys back to the UI.
 */

const defaultOllamaBaseUrl = 'http://localhost:11434'
const keyedProviders: ModelProvider[] = ['graphrt', 'openai', 'anthropic', 'gemini', 'deepseek']

interface SampleCredentialsState {
  configuredProviders: Set<ModelProvider>
  ollamaBaseUrl: string
  defaultModel: ModelChoice
  /** Names of workflow secrets that have a value (the value itself is dropped). */
  configuredSecretNames: Set<string>
  /** Secrets saved in the app (Add secret, Replace), like the backend's saved-secrets index. */
  savedSecrets: Map<string, SampleSavedSecret>
  /** Local CLIs the user turned on in graphrt. */
  enabledLocalClis: Set<LocalCliProvider>
  /** Claude Code calls skip the gateway of its own settings. */
  usesClaudePlan: boolean
  welcomeChoice: WelcomeChoice | null
  /** The connected Azure OpenAI resource (its key is dropped, as for the other providers). */
  azureOpenai: AzureOpenAiSettings | null
  /** The connected Amazon Bedrock account (its secret is dropped, as for the other providers). */
  bedrock: BedrockSettings | null
}

interface SampleSavedSecret {
  note: string | null
  createdAt: string
  updatedAt: string
}

function createInitialState(): SampleCredentialsState {
  return {
    configuredProviders: new Set<ModelProvider>(['openai']),
    ollamaBaseUrl: defaultOllamaBaseUrl,
    // Saved before OpenAI announced its shutdown (the recommended model was gpt-4o-mini then): the preview shows
    // what such a person sees in Connections and the builder.
    defaultModel: { provider: 'openai', name: 'gpt-4o-mini' },
    configuredSecretNames: new Set<string>(['GOOGLE_PLACES_API_KEY']),
    savedSecrets: new Map<string, SampleSavedSecret>(),
    enabledLocalClis: new Set<LocalCliProvider>(),
    usesClaudePlan: false,
    welcomeChoice: null,
    azureOpenai: null,
    bedrock: null,
  }
}

/** What the preview "detects": Claude Code installed and signed in, Gemini CLI installed, the others not installed. */
const sampleLocalCliDetections: Record<LocalCliProvider, Omit<LocalCliStatus, 'enabled' | 'planBehindGateway' | 'usesOwnPlan'>> = {
  'claude-code-cli': {
    installed: true,
    version: '2.1.330 (Claude Code)',
    problem: null,
    path: '/Users/you/.local/bin/claude',
    signIn: 'signed_in',
    installUrl: 'https://docs.claude.com/en/docs/claude-code/setup',
  },
  'codex-cli': {
    installed: false,
    version: null,
    problem: null,
    path: null,
    signIn: 'unknown',
    installUrl: 'https://developers.openai.com/codex/cli',
  },
  'gemini-cli': {
    installed: true,
    version: '0.71.0',
    problem: null,
    path: '/opt/homebrew/bin/gemini',
    signIn: 'unknown',
    installUrl: 'https://github.com/google-gemini/gemini-cli',
  },
  'cursor-cli': {
    installed: false,
    version: null,
    problem: null,
    path: null,
    signIn: 'unknown',
    installUrl: 'https://cursor.com/docs/cli/installation',
  },
  'copilot-cli': {
    installed: false,
    version: null,
    problem: null,
    path: null,
    signIn: 'unknown',
    installUrl: 'https://docs.github.com/en/copilot/how-tos/set-up/install-copilot-cli',
  },
  'opencode-cli': {
    installed: false,
    version: null,
    problem: null,
    path: null,
    signIn: 'unknown',
    installUrl: 'https://opencode.ai/docs/',
  },
  'qwen-code-cli': {
    installed: false,
    version: null,
    problem: null,
    path: null,
    signIn: 'unknown',
    installUrl: 'https://github.com/QwenLM/qwen-code',
  },
}

const localCliProviderOrder = localCliProviders
const ollamaDownloadUrl = 'https://ollama.com/download'

function isLocalCli(provider: ModelProvider): provider is LocalCliProvider {
  return isLocalCliProvider(provider)
}

function readLocalCliStatus(provider: LocalCliProvider): LocalCliStatus {
  return { ...sampleLocalCliDetections[provider], enabled: credentialsState.enabledLocalClis.has(provider), ...(provider === 'claude-code-cli' && credentialsState.usesClaudePlan ? { usesOwnPlan: true } : {}) }
}

function isLocalCliUsable(provider: LocalCliProvider): boolean {
  return credentialsState.enabledLocalClis.has(provider) && sampleLocalCliDetections[provider].installed
}

/** Secrets the sample agents declare, as the Connections design shows them (screen 21). */
const sampleAgentSecrets: Array<Omit<WorkflowSecretOverview, 'configured' | 'mcpServers' | 'note' | 'createdAt' | 'updatedAt'>> = [
  {
    name: 'GOOGLE_PLACES_API_KEY',
    description: 'Google Places API key',
    isSecret: true,
    required: true,
    agents: [{ agentId: 'maps-leads', agentName: 'Maps leads to WhatsApp' }],
  },
]

let credentialsState = createInitialState()

/** True when the provider can be used: a stored key, Ollama (needs none), or a turned-on installed CLI. */
export function isSampleProviderConfigured(provider: ModelProvider): boolean {
  if (isLocalCli(provider)) return isLocalCliUsable(provider)
  return provider === 'ollama' || credentialsState.configuredProviders.has(provider)
}

/** The sample default model (the sample builder uses it to decide `missing_credentials`). */
export function readSampleDefaultModel(): ModelChoice {
  return { ...credentialsState.defaultModel }
}

/** @throws BackendError - `invalid_input` for Ollama or a blank key */
function storeApiKey(provider: ModelProvider, apiKey: string): void {
  if (provider === 'ollama') throw new BackendError('invalid_input', 'Ollama runs locally and needs no key')
  requireText(apiKey, 'paste the API key')
  credentialsState.configuredProviders.add(provider)
}

function removeApiKey(provider: ModelProvider): void {
  credentialsState.configuredProviders.delete(provider)
  if (provider === 'azure-openai') credentialsState.azureOpenai = null
  if (provider === 'bedrock') credentialsState.bedrock = null
}

/**
 * Pretends to ask Bedrock like the backend does: a secret containing "wrong" is refused, a model
 * containing "missing" is unknown, one containing "denied" may not be used by the key.
 *
 * @throws BackendError - `invalid_input` for a blank region or access key ID, or no secret
 */
function connectSampleBedrock(input: BedrockInput): BedrockCheck {
  const region = requireText(input.region, 'Type the AWS region, e.g. us-east-1').toLowerCase()
  const accessKeyId = requireText(input.accessKeyId, 'Paste the access key ID of your AWS access key')
  const secret = input.secretAccessKey?.trim() ?? ''
  if (!secret && !credentialsState.configuredProviders.has('bedrock')) {
    throw new BackendError('invalid_input', 'Paste the secret access key of your AWS access key')
  }
  const listed = [...new Set(input.models.map((id) => id.trim()).filter((id) => id.length > 0))]
  const models = listed.length > 0 ? listed : ['us.anthropic.claude-haiku-4-5-20251001-v1:0', 'us.anthropic.claude-sonnet-4-6']
  if (secret.includes('wrong')) return { ok: false, problems: [{ kind: 'key_rejected' }], reachableModels: [] }
  const problems: BedrockCheck['problems'] = []
  for (const model of models) {
    if (model.includes('missing')) problems.push({ kind: 'model_not_found', model, message: 'The provided model identifier is invalid.' })
    if (model.includes('denied')) problems.push({ kind: 'no_model_access', model, message: 'not authorized to perform bedrock:InvokeModel' })
  }
  const reachableModels = models.filter((model) => !model.includes('missing') && !model.includes('denied'))
  if (problems.length > 0) return { ok: false, problems, reachableModels }
  credentialsState.configuredProviders.add('bedrock')
  credentialsState.bedrock = { region, accessKeyId, models }
  return { ok: true, problems: [], reachableModels }
}

/**
 * Pretends to ask Azure like the backend does: a key containing "wrong" is refused, a deployment
 * containing "missing" does not exist, an endpoint not on azure.com answers as something else.
 *
 * @throws BackendError - `invalid_input` for a blank or non-https endpoint, no deployment, or no key
 */
function connectSampleAzureOpenAi(input: AzureOpenAiInput): AzureCheck {
  const endpoint = requireText(input.endpoint, 'Paste the endpoint of your Azure OpenAI resource')
  const match = /^https:\/\/([^/?#]+)/i.exec(endpoint)
  if (!match) throw new BackendError('invalid_input', 'The endpoint should look like https://your-resource.openai.azure.com')
  const deployments = [...new Set(input.deployments.map((name) => name.trim()).filter((name) => name.length > 0))]
  if (deployments.length === 0) throw new BackendError('invalid_input', 'Add the name of at least one deployment')
  const apiKey = input.apiKey?.trim() ?? ''
  if (!apiKey && !credentialsState.configuredProviders.has('azure-openai')) {
    throw new BackendError('invalid_input', 'Paste the key of your Azure OpenAI resource')
  }
  if (!match[1].toLowerCase().endsWith('.azure.com')) return { ok: false, problems: [{ kind: 'not_azure_open_ai' }], reachableDeployments: [] }
  if (apiKey.includes('wrong')) return { ok: false, problems: [{ kind: 'key_rejected' }], reachableDeployments: [] }
  const missing = deployments.filter((name) => name.includes('missing'))
  const reachableDeployments = deployments.filter((name) => !missing.includes(name))
  if (missing.length > 0) {
    return { ok: false, problems: missing.map((deployment) => ({ kind: 'deployment_not_found', deployment })), reachableDeployments }
  }
  credentialsState.configuredProviders.add('azure-openai')
  credentialsState.azureOpenai = {
    endpoint: `https://${match[1].toLowerCase()}`,
    deployments,
    apiVersion: input.apiVersion?.trim() || null,
    embeddingDeployment: input.embeddingDeployment?.trim() || null,
  }
  return { ok: true, problems: [], reachableDeployments }
}

function listStatuses(): ProviderStatus[] {
  const keyedStatuses: ProviderStatus[] = keyedProviders.map((provider) => ({
    provider,
    configured: credentialsState.configuredProviders.has(provider),
    baseUrl: null,
    localCli: null,
  }))
  const azure = credentialsState.azureOpenai
  const azureStatus: ProviderStatus = {
    provider: 'azure-openai',
    configured: azure !== null && credentialsState.configuredProviders.has('azure-openai'),
    baseUrl: null,
    azureOpenai: azure,
    localCli: null,
  }
  const bedrock = credentialsState.bedrock
  const bedrockStatus: ProviderStatus = {
    provider: 'bedrock',
    configured: bedrock !== null && credentialsState.configuredProviders.has('bedrock'),
    baseUrl: null,
    bedrock,
    localCli: null,
  }
  const localCliStatuses = localCliProviderOrder.map(readLocalCliProviderStatus)
  return [...keyedStatuses, azureStatus, bedrockStatus, { provider: 'ollama', configured: true, baseUrl: credentialsState.ollamaBaseUrl, localCli: null }, ...localCliStatuses]
}

function readLocalCliProviderStatus(provider: LocalCliProvider): ProviderStatus {
  return { provider, configured: isLocalCliUsable(provider), baseUrl: null, localCli: readLocalCliStatus(provider) }
}

/** The backend's recommended model per key-based provider (`recommended` of `src/lib/modelLifecycle.json`). */
const recommendedKeyedModels: Partial<Record<ModelProvider, string>> = modelLifecycle.recommended

/** Another usable default once the default's CLI is turned off: a keyed provider, else Ollama. */
function pickFallbackDefaultModel(): ModelChoice {
  const keyedProvider = keyedProviders.find((provider) => credentialsState.configuredProviders.has(provider))
  if (keyedProvider) return { provider: keyedProvider, name: recommendedKeyedModels[keyedProvider] ?? sampleModelIdsByProvider[keyedProvider][0].id }
  return { provider: 'ollama', name: 'llama3.2' }
}

/** @throws BackendError - `invalid_input` for a provider that is not a CLI, or turning on one that is not installed */
function storeLocalCliEnabled(provider: ModelProvider, enabled: boolean): ProviderStatus {
  if (!isLocalCli(provider)) throw new BackendError('invalid_input', `${provider} is not a command-line tool on this computer`)
  if (enabled && !sampleLocalCliDetections[provider].installed) {
    throw new BackendError('invalid_input', `${localCliShortNames[provider]} is not installed on this computer`)
  }
  if (enabled) credentialsState.enabledLocalClis.add(provider)
  else credentialsState.enabledLocalClis.delete(provider)
  if (!enabled && credentialsState.defaultModel.provider === provider) credentialsState.defaultModel = pickFallbackDefaultModel()
  return readLocalCliProviderStatus(provider)
}

/** Pretends to run one tiny prompt: answers when the CLI is turned on and installed. */
function storeUsesOwnPlan(provider: LocalCliProvider, usesOwnPlan: boolean): ProviderStatus {
  if (provider !== 'claude-code-cli') throw new BackendError('invalid_input', `${provider} has no gateway setting`)
  credentialsState.usesClaudePlan = usesOwnPlan
  return readLocalCliProviderStatus(provider)
}

function checkSampleLocalCli(provider: LocalCliProvider): LocalCliCheckResult {
  const shortName = localCliShortNames[provider]
  if (!sampleLocalCliDetections[provider].installed) return { ok: false, message: `${shortName} is not installed on this computer` }
  if (!credentialsState.enabledLocalClis.has(provider)) return { ok: false, message: `${shortName} is turned off in graphrt: turn it on first` }
  return { ok: true, message: `${shortName} answered in 2.1 s` }
}

function readInstallUrl(provider: InstallableModelProvider): string {
  return provider === 'ollama' ? ollamaDownloadUrl : sampleLocalCliDetections[provider].installUrl
}

function openSampleInstallPage(provider: InstallableModelProvider): void {
  window.open(readInstallUrl(provider), '_blank', 'noopener,noreferrer')
}

/** @throws BackendError - `invalid_input` for a blank or non-http address */
function storeOllamaBaseUrl(baseUrl: string): void {
  const trimmedBaseUrl = requireText(baseUrl, 'enter the Ollama address')
  if (!/^https?:\/\//.test(trimmedBaseUrl)) throw new BackendError('invalid_input', 'the Ollama address must start with http:// or https://')
  credentialsState.ollamaBaseUrl = trimmedBaseUrl
}

/** @throws BackendError - `invalid_input` for a blank model name */
function storeDefaultModel(choice: ModelChoice): void {
  requireText(choice.name, 'pick a model')
  if (isLocalCli(choice.provider) && !isLocalCliUsable(choice.provider)) {
    throw new BackendError('invalid_input', `turn on ${localCliShortNames[choice.provider]} in Connections first`)
  }
  credentialsState.defaultModel = { ...choice }
}

const workflowSecretNamePattern = /^[A-Za-z_][A-Za-z0-9_]{0,63}$/

/** Names the user types: `MY_SERVER_TOKEN` (same rule as `workflow_secrets/saved.rs`). */
const newSecretNamePattern = /^[A-Z][A-Z0-9_]{0,63}$/
const secretValueMaxBytes = 16 * 1024
const secretNoteMaxChars = 200

/** Records a save in the saved-secrets index; `note` undefined keeps the stored one. */
function recordSecretSave(name: string, note?: string | null): void {
  const now = new Date().toISOString()
  const previousRecord = credentialsState.savedSecrets.get(name)
  credentialsState.savedSecrets.set(name, {
    note: note === undefined ? (previousRecord?.note ?? null) : note,
    createdAt: previousRecord?.createdAt ?? now,
    updatedAt: now,
  })
}

/** @throws BackendError - `invalid_input` for a blank or too large value */
function requireSecretValue(name: string, value: string): void {
  requireText(value, `the value for ${name} is empty`)
  if (new TextEncoder().encode(value).length > secretValueMaxBytes) {
    throw new BackendError('invalid_input', `the value for ${name} is too large (at most 16 KB)`)
  }
}

/** @throws BackendError - `invalid_input` for a malformed name or blank value */
function storeWorkflowSecret(name: string, value: string): void {
  if (!workflowSecretNamePattern.test(name)) throw new BackendError('invalid_input', 'secret names use letters, digits and underscores')
  requireSecretValue(name, value)
  credentialsState.configuredSecretNames.add(name)
  recordSecretSave(name)
}

/**
 * The sample agents declare no plain settings (`listSampleWorkflowSecrets` lists none), so
 * this only checks the value and returns the agent unchanged.
 *
 * @throws BackendError - `invalid_input` for an empty value
 */
function saveSampleAgentSetting(agentId: string, name: string, value: string): Agent {
  if (value.trim() === '') throw new BackendError('invalid_input', `type a value for ${name}`)
  return readStoredAgent(agentId)
}

/** @throws BackendError - `invalid_input` for a malformed name, bad value, long note or a name already saved */
function addSampleWorkflowSecret(secret: NewWorkflowSecret): void {
  const name = secret.name.trim()
  if (!newSecretNamePattern.test(name)) {
    throw new BackendError(
      'invalid_input',
      'secret names use capital letters, digits and underscores (like MY_SERVER_TOKEN), start with a letter and are at most 64 characters',
    )
  }
  const note = secret.note?.trim() || null
  if (note && note.length > secretNoteMaxChars) throw new BackendError('invalid_input', 'the note is too long (at most 200 characters)')
  if (credentialsState.configuredSecretNames.has(name)) {
    throw new BackendError('invalid_input', `a secret named ${name} is already saved; use Replace to change its value`)
  }
  requireSecretValue(name, secret.value)
  credentialsState.configuredSecretNames.add(name)
  recordSecretSave(name, note)
}

function removeSampleWorkflowSecret(name: string): void {
  credentialsState.configuredSecretNames.delete(name)
  credentialsState.savedSecrets.delete(name)
}

function emptySecretOverview(name: string, required: boolean): WorkflowSecretOverview {
  return { name, description: null, isSecret: true, required, configured: false, agents: [], mcpServers: [], note: null, createdAt: null, updatedAt: null }
}

/**
 * The sample agents' workflows declare no `env` values, so this is empty; tests that
 * need secrets stub it.
 */
function listSampleWorkflowSecrets(_agentId: string): WorkflowSecretStatus[] {
  return []
}

/**
 * Every sample secret name with its status: the agents' secrets, the sample MCP servers'
 * ones and the ones saved in the app.
 */
function listAllSampleWorkflowSecrets(): WorkflowSecretOverview[] {
  const secretsByName = new Map<string, WorkflowSecretOverview>()
  for (const agentSecret of sampleAgentSecrets) {
    secretsByName.set(agentSecret.name, { ...emptySecretOverview(agentSecret.name, agentSecret.required), ...agentSecret, agents: [...agentSecret.agents] })
  }
  for (const server of readSampleMcpServers()) {
    const serverSecretNames = [...server.secretEnv, ...(server.bearerTokenSecret ? [server.bearerTokenSecret] : [])]
    for (const secretName of serverSecretNames) {
      const secret = secretsByName.get(secretName) ?? emptySecretOverview(secretName, true)
      secret.mcpServers.push(server.name)
      secretsByName.set(secretName, secret)
    }
  }
  for (const [secretName, savedSecret] of credentialsState.savedSecrets) {
    const secret = secretsByName.get(secretName) ?? emptySecretOverview(secretName, false)
    secretsByName.set(secretName, { ...secret, ...savedSecret })
  }
  return [...secretsByName.values()]
    .map((secret) => ({ ...secret, configured: credentialsState.configuredSecretNames.has(secret.name) }))
    .sort((first, second) => first.name.localeCompare(second.name))
}

/** Whether a sample workflow secret was set (tests read this after saving). */
export function isSampleWorkflowSecretConfigured(name: string): boolean {
  return credentialsState.configuredSecretNames.has(name)
}

/** What each provider's model list looks like, for the browser preview. */
const sampleModelIdsByProvider: Record<ModelProvider, AvailableModel[]> = {
  graphrt: [{ id: 'graphrt-auto', displayName: 'Graphrt Router Model' }],
  openai: listedModels(['gpt-4.1', 'gpt-4.1-mini', 'gpt-4o', 'gpt-4o-mini', 'gpt-5.4', 'gpt-5.4-mini', 'gpt-6-luna']),
  anthropic: listedModels(['claude-haiku-5-5', 'claude-opus-5-5', 'claude-sonnet-5-5']),
  gemini: listedModels(['gemini-3.8-flash', 'gemini-flash-latest', 'gemini-pro-latest']),
  deepseek: listedModels(['deepseek-flash', 'deepseek-v4-pro']),
  // The connected deployments are listed instead (see `listSampleAvailableModels`).
  'azure-openai': [],
  // The connected model IDs are listed instead (see `listSampleAvailableModels`).
  bedrock: [],
  ollama: listedModels(['llama3.2', 'qwen2.5:14b']),
  'claude-code-cli': [
    { id: 'default', displayName: 'CLI default' },
    { id: 'sonnet', displayName: 'Sonnet (latest)' },
    { id: 'opus', displayName: 'Opus (latest)' },
    { id: 'haiku', displayName: 'Haiku (latest)' },
  ],
  'codex-cli': [{ id: 'default', displayName: 'CLI default' }, ...listedModels(['gpt-5.5', 'gpt-5.4', 'gpt-5.4-mini', 'gpt-5.3-codex'])],
  'gemini-cli': [
    { id: 'default', displayName: 'CLI default' },
    { id: 'auto', displayName: 'Auto' },
    { id: 'pro', displayName: 'Pro (latest)' },
    { id: 'flash', displayName: 'Flash (latest)' },
    { id: 'flash-lite', displayName: 'Flash-Lite (latest)' },
  ],
  'cursor-cli': [{ id: 'default', displayName: 'CLI default' }, { id: 'auto', displayName: 'Auto' }],
  'copilot-cli': [{ id: 'default', displayName: 'CLI default' }, { id: 'auto', displayName: 'Auto' }],
  'opencode-cli': [{ id: 'default', displayName: 'CLI default' }],
  'qwen-code-cli': [{ id: 'default', displayName: 'CLI default' }, ...listedModels(['qwen3-coder-plus'])],
}

function listedModels(modelIds: string[]): AvailableModel[] {
  return modelIds.map((id) => ({ id, displayName: null }))
}

/** Sample lists for every provider that is set up (Ollama included, as if it were running). */
function listSampleAvailableModels(): ProviderModels[] {
  return listStatuses()
    .filter((status) => status.configured)
    .map((status) => ({
      provider: status.provider,
      models:
        status.provider === 'azure-openai'
          ? listedModels(status.azureOpenai?.deployments ?? [])
          : status.provider === 'bedrock'
            ? listedModels(status.bedrock?.models ?? [])
            : sampleModelIdsByProvider[status.provider].map((model) => ({ ...model })),
      error: null,
    }))
}

export const sampleCredentialsBackend = {
  setApiKey: (provider: ModelProvider, apiKey: string): Promise<void> => respondWith(() => storeApiKey(provider, apiKey)),
  deleteApiKey: (provider: ModelProvider): Promise<void> => respondWith(() => removeApiKey(provider)),
  connectAzureOpenAi: (input: AzureOpenAiInput): Promise<AzureCheck> => respondWith(() => connectSampleAzureOpenAi(input)),
  connectBedrock: (input: BedrockInput): Promise<BedrockCheck> => respondWith(() => connectSampleBedrock(input)),
  listProviderStatuses: (_refresh = false): Promise<ProviderStatus[]> => respondWith(listStatuses),
  setLocalCliEnabled: (provider: LocalCliProvider, enabled: boolean): Promise<ProviderStatus> =>
    respondWith(() => storeLocalCliEnabled(provider, enabled)),

  setLocalCliUsesOwnPlan: (provider: LocalCliProvider, usesOwnPlan: boolean): Promise<ProviderStatus> => respondWith(() => storeUsesOwnPlan(provider, usesOwnPlan)),
  /** The browser preview shows Ollama as running with two models, like the rest of the sample data. */
  checkOllama: (): Promise<OllamaCheck> => respondWith(() => ({ state: 'running', baseUrl: credentialsState.ollamaBaseUrl, models: ['llama3.2', 'qwen2.5:14b'] })),
  checkLocalCli: (provider: LocalCliProvider): Promise<LocalCliCheckResult> => respondWith(() => checkSampleLocalCli(provider)),
  getWelcomeChoice: (): Promise<WelcomeChoice | null> => respondWith(() => credentialsState.welcomeChoice),
  setWelcomeChoice: (choice: WelcomeChoice): Promise<void> =>
    respondWith(() => {
      credentialsState.welcomeChoice = choice
    }),
  openModelInstallPage: (provider: InstallableModelProvider): Promise<void> => respondWith(() => openSampleInstallPage(provider)),
  getDefaultModel: (): Promise<ModelChoice> => respondWith(readSampleDefaultModel),
  setDefaultModel: (choice: ModelChoice): Promise<void> => respondWith(() => storeDefaultModel(choice)),
  setOllamaBaseUrl: (baseUrl: string): Promise<void> => respondWith(() => storeOllamaBaseUrl(baseUrl)),
  listAvailableModels: (_refresh: boolean): Promise<ProviderModels[]> => respondWith(listSampleAvailableModels),
  listWorkflowSecrets: (agentId: string): Promise<WorkflowSecretStatus[]> => respondWith(() => listSampleWorkflowSecrets(agentId)),
  listAllWorkflowSecrets: (): Promise<WorkflowSecretOverview[]> => respondWith(listAllSampleWorkflowSecrets),
  setWorkflowSecret: (name: string, value: string): Promise<void> => respondWith(() => storeWorkflowSecret(name, value)),
  setAgentSetting: (agentId: string, name: string, value: string): Promise<Agent> => respondWith(() => saveSampleAgentSetting(agentId, name, value)),
  addWorkflowSecret: (secret: NewWorkflowSecret): Promise<void> => respondWith(() => addSampleWorkflowSecret(secret)),
  deleteWorkflowSecret: (name: string): Promise<void> => respondWith(() => removeSampleWorkflowSecret(name)),
}

/** Restores the sample keys, default model, local CLI switches and Welcome choice (use in test `beforeEach`). */
export function resetSampleCredentials(): void {
  credentialsState = createInitialState()
}
