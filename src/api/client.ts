import { getHost, hasRealBackend as hostHasRealBackend, type ProgressChannel } from '@/host'
import { messages } from '@/i18n'
import { genericErrorMessage } from '@/lib/errors'
import type { GraphProblem } from './agentGraphTypes'
import type { DeployFix, DeployProblem, DeployProvider } from './deployTypes'
import type { PluginPermissions } from './pluginTypes'
import type { BackendErrorCode } from './types'

/**
 * Low-level bridge to the Rust backend.
 *
 * Every call goes through the host (`src/host`): Tauri `invoke` in the desktop app, HTTP to the
 * builder server in Graphrt Studio. In the browser preview (`pnpm dev`) and in tests there is
 * no backend, so feature modules fall back to
 * sample data: they check `__SAMPLE_BACKEND__ && !hasRealBackend()` and return mocks
 * instead. `__SAMPLE_BACKEND__` is a build-time constant (see vite.config.ts), false in
 * the production desktop build, so the sample backend is not shipped there.
 */

/**
 * True when a real backend answers (the desktop app or the Studio server); false in the
 * browser preview and jsdom, where feature modules answer from the sample backend. What the
 * person's own computer can do is a host capability instead (`hostCan` in `src/host`).
 */
export function hasRealBackend(): boolean {
  return hostHasRealBackend()
}

/** Who wants to know that Graphrt Credit refused a call (the dialog host). */
const creditRefusalListeners = new Set<(details: CreditRequiredDetails) => void>()

/**
 * Listens for refused Graphrt Credit calls, wherever they came from (the builder, a chat change,
 * a test run), so one dialog can offer the way out. Returns the unsubscribe function.
 */
export function onCreditRefusal(listener: (details: CreditRequiredDetails) => void): () => void {
  creditRefusalListeners.add(listener)
  return () => creditRefusalListeners.delete(listener)
}

export function notifyCreditRefusal(details: CreditRequiredDetails | null): void {
  if (!details) return
  for (const listener of creditRefusalListeners) listener(details)
}

/** `version_conflict`: the edit was made on `baseVersion`, the agent is at `latestVersion` now. */
export interface VersionConflictDetails {
  baseVersion: number
  latestVersion: number
}

/** `invalid_graph`: the blocking problems of the edited graph. */
export interface InvalidGraphDetails {
  problems: GraphProblem[]
}

/** Why the system keyring cannot be used (the backend's `CredentialStoreProblem`). */
export type CredentialStoreProblemReason = 'no_default_keyring' | 'not_running' | 'locked'

const credentialStoreProblemReasons: readonly string[] = ['no_default_keyring', 'not_running', 'locked'] satisfies CredentialStoreProblemReason[]

/** `credential_store_unavailable`: what is wrong with the system keyring. */
export interface CredentialStoreUnavailableDetails {
  reason: CredentialStoreProblemReason
}

/** `needs_newer_app`: the plugin needs a newer version of the app; nothing was installed. */
export interface NeedsNewerAppDetails {
  /** The oldest app version that can use the plugin, or null when only "a newer one" is known. */
  minVersion: string | null
  /** The version of the app that refused. */
  appVersion: string | null
}

/** `plugin_asks_for_more`: the verified package asks for more than was approved; nothing was installed. */
export interface PluginAsksForMoreDetails {
  plugin: string
  version: string
  /** Everything the package asks for (not only the new part): approving exactly this installs it. */
  requested: PluginPermissions
}

/** The steps a paused run uses that the installed version of one plugin no longer has. */
export interface GoneSteps {
  plugin: string
  version: string
  steps: string[]
}

/** `plugin_steps_gone`: per plugin, its installed version and the steps it dropped. */
export interface PluginStepsGoneDetails {
  plugins: GoneSteps[]
}

/** `draft_not_valid`: the last technical problem of the draft, for a "details" line. */
export interface DraftNotValidDetails {
  problem: string
}

/** `plugin_step_failed`: the error kind the plugin reported (`setup_required`, `auth_error`…). */
export interface PluginStepFailedDetails {
  kind: string
}

/** `online_switch_failed`: the release asked for and the one that stays in use (null before any). */
export interface OnlineSwitchFailedDetails {
  releaseNumber: number
  inUseNumber: number | null
}

/** Why Graphrt Credit refused a model call (the router's 402 codes). */
export type CreditRequiredReason = 'insufficient_credit' | 'confirm_required' | 'member_cap_exceeded'

/** `credit_required`: why, and the router's own words (the estimate and balance, when it gave them). */
export interface CreditRequiredDetails {
  reason: CreditRequiredReason
  detail: string
  /** The router's one time token for a `confirm_required`, when it gave one. */
  confirmToken?: string | null
}

/** Structured data per error code; codes not listed carry none. */
export interface BackendErrorDetailsByCode {
  credential_store_unavailable: CredentialStoreUnavailableDetails
  version_conflict: VersionConflictDetails
  invalid_graph: InvalidGraphDetails
  builder_busy: null
  needs_newer_app: NeedsNewerAppDetails
  plugin_asks_for_more: PluginAsksForMoreDetails
  draft_not_valid: DraftNotValidDetails
  plugin_step_failed: PluginStepFailedDetails
  plugin_steps_gone: PluginStepsGoneDetails
  online_switch_failed: OnlineSwitchFailedDetails
  deploy_failed: DeployProblem
  credit_required: CreditRequiredDetails
}

/** The details a code carries: its entry in {@link BackendErrorDetailsByCode}, else null. */
export type BackendErrorDetails<Code extends BackendErrorCode = BackendErrorCode> = Code extends keyof BackendErrorDetailsByCode
  ? BackendErrorDetailsByCode[Code] | null
  : null

/**
 * Error thrown by {@link callBackend} with the backend's stable code.
 *
 * `details` is typed by `code` (see {@link BackendErrorDetailsByCode}); narrow with
 * {@link isBackendErrorWithCode} to read it. It is null when the backend sent none
 * or sent a shape this version of the app does not understand.
 */
export class BackendError<Code extends BackendErrorCode = BackendErrorCode> extends Error {
  readonly code: Code
  readonly details: BackendErrorDetails<Code>

  constructor(code: Code, message: string, details?: BackendErrorDetails<Code>) {
    super(message)
    this.name = 'BackendError'
    this.code = code
    this.details = (details ?? null) as BackendErrorDetails<Code>
  }
}

/**
 * Whether `error` is a {@link BackendError} with `code`, narrowing its `details`.
 *
 * @example
 * if (isBackendErrorWithCode(error, 'version_conflict')) error.details?.latestVersion
 */
export function isBackendErrorWithCode<Code extends BackendErrorCode>(error: unknown, code: Code): error is BackendError<Code> {
  return error instanceof BackendError && error.code === code
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null
}

/** Keeps the details of the codes that carry any, when they have the expected shape. */
export function parseBackendErrorDetails(code: BackendErrorCode, rawDetails: unknown): BackendErrorDetails {
  if (!isRecord(rawDetails)) return null
  if (code === 'version_conflict') {
    const { baseVersion, latestVersion } = rawDetails
    return typeof baseVersion === 'number' && typeof latestVersion === 'number' ? { baseVersion, latestVersion } : null
  }
  if (code === 'invalid_graph') {
    return Array.isArray(rawDetails.problems) ? { problems: rawDetails.problems as GraphProblem[] } : null
  }
  if (code === 'credential_store_unavailable') {
    const { reason } = rawDetails
    return typeof reason === 'string' && credentialStoreProblemReasons.includes(reason) ? { reason: reason as CredentialStoreProblemReason } : null
  }
  if (code === 'draft_not_valid') {
    return typeof rawDetails.problem === 'string' ? { problem: rawDetails.problem } : null
  }
  if (code === 'plugin_step_failed') {
    return typeof rawDetails.kind === 'string' && rawDetails.kind ? { kind: rawDetails.kind } : null
  }
  if (code === 'plugin_steps_gone') return parsePluginStepsGone(rawDetails)
  if (code === 'online_switch_failed') {
    const { releaseNumber, inUseNumber } = rawDetails
    if (typeof releaseNumber !== 'number') return null
    return { releaseNumber, inUseNumber: typeof inUseNumber === 'number' ? inUseNumber : null }
  }
  if (code === 'needs_newer_app') {
    const { minVersion, appVersion } = rawDetails
    return { minVersion: typeof minVersion === 'string' ? minVersion : null, appVersion: typeof appVersion === 'string' ? appVersion : null }
  }
  if (code === 'plugin_asks_for_more') return parsePluginAsksForMore(rawDetails)
  if (code === 'credit_required') {
    const { reason, detail } = rawDetails
    if (reason !== 'insufficient_credit' && reason !== 'confirm_required') return null
    return { reason, detail: typeof detail === 'string' ? detail : '' }
  }
  if (code === 'deploy_failed') return parseDeployProblem(rawDetails)
  return null
}

function isTextList(value: unknown): value is string[] {
  return Array.isArray(value) && value.every((item) => typeof item === 'string')
}

/** `plugin_asks_for_more` details, when every permission has the shape the app sends back. */
function parsePluginAsksForMore(rawDetails: Record<string, unknown>): PluginAsksForMoreDetails | null {
  const { plugin, version, requested } = rawDetails
  if (typeof plugin !== 'string' || typeof version !== 'string' || !isRecord(requested)) return null
  const { network, secrets, env, secretNames = [], domains = [], readFolders = [], writeFolders = [], programs = [], anyProgram = false } = requested
  if (typeof network !== 'boolean' || typeof secrets !== 'boolean' || typeof anyProgram !== 'boolean') return null
  const lists = [env, secretNames, domains, readFolders, writeFolders, programs]
  if (!lists.every(isTextList)) return null
  const [envList, secretNameList, domainList, readList, writeList, programList] = lists as string[][]
  return {
    plugin,
    version,
    requested: { network, secrets, env: envList, secretNames: secretNameList, domains: domainList, readFolders: readList, writeFolders: writeList, programs: programList, anyProgram },
  }
}

/** `plugin_steps_gone` details; null unless every entry has a plugin, a version and steps. */
function parsePluginStepsGone(rawDetails: Record<string, unknown>): PluginStepsGoneDetails | null {
  if (!Array.isArray(rawDetails.plugins) || rawDetails.plugins.length === 0) return null
  const plugins: GoneSteps[] = []
  for (const entry of rawDetails.plugins as unknown[]) {
    if (!isRecord(entry) || typeof entry.plugin !== 'string' || typeof entry.version !== 'string' || !Array.isArray(entry.steps)) return null
    const steps = entry.steps.filter((step): step is string => typeof step === 'string')
    if (steps.length === 0) return null
    plugins.push({ plugin: entry.plugin, version: entry.version, steps })
  }
  return { plugins }
}

const deployProviders: readonly string[] = ['fly', 'google_cloud', 'aws', 'azure', 'kubernetes'] satisfies DeployProvider[]

function textOrNull(value: unknown): string | null {
  return typeof value === 'string' ? value : null
}

/** `deploy_failed` details: a provider's refusal, explained, with its fix (`DeployProblem`). */
function parseDeployProblem(rawDetails: Record<string, unknown>): DeployProblem | null {
  const { provider, kind, message, technical, fix } = rawDetails
  if (typeof provider !== 'string' || !deployProviders.includes(provider) || typeof kind !== 'string' || typeof message !== 'string') return null
  let parsedFix: DeployFix | null = null
  if (isRecord(fix) && fix.kind === 'sign_in_again') parsedFix = { kind: 'sign_in_again' }
  else if (isRecord(fix) && fix.kind === 'open_page' && typeof fix.url === 'string') parsedFix = { kind: 'open_page', url: fix.url }
  else if (isRecord(fix) && fix.kind === 'connect_again' && typeof fix.provider === 'string' && deployProviders.includes(fix.provider)) parsedFix = { kind: 'connect_again', provider: fix.provider as DeployProvider }
  return {
    provider: provider as DeployProvider,
    kind,
    message,
    technical: typeof technical === 'string' ? technical : '',
    project: textOrNull(rawDetails.project),
    service: textOrNull(rawDetails.service),
    role: textOrNull(rawDetails.role),
    fix: parsedFix,
  }
}

/**
 * What is wrong with the system keyring and how to fix it, in the user's language.
 */
function describeCredentialStoreProblem(reason: CredentialStoreProblemReason): string {
  const t = messages().platform
  if (reason === 'no_default_keyring') return t.keyringNoDefault
  if (reason === 'not_running') return t.keyringNotRunning
  return t.keyringLocked
}

/**
 * What a backend error says on screen. The backend writes English; an error people can act
 * on without reading a technical reason is said in the app's language instead. Screens show
 * `error.message` as is, so the translation happens where the error is built.
 */
function localizedBackendMessage(code: BackendErrorCode, backendMessage: string, details: BackendErrorDetails): string {
  if (code === 'credential_store_unavailable') {
    // The backend's own wording stays the fallback for a reason this version does not know.
    const reason = (details as CredentialStoreUnavailableDetails | null)?.reason
    return reason ? describeCredentialStoreProblem(reason) : backendMessage
  }
  if (code === 'draft_not_valid') return messages().newAgent.modelCouldNotWriteAgent
  if (code === 'credit_required') {
    const reason = (details as CreditRequiredDetails | null)?.reason
    if (reason === 'insufficient_credit') return messages().graphrtCredit.refusedInsufficientShort
    if (reason === 'confirm_required') return messages().graphrtCredit.refusedConfirmShort
    return backendMessage
  }
  if (code === 'plugin_steps_gone') {
    const gone = (details as PluginStepsGoneDetails | null)?.plugins
    if (!gone) return backendMessage
    const t = messages().plugins
    const stepCount = gone.reduce((count, plugin) => count + plugin.steps.length, 0)
    const what = gone.map((plugin) => t.errorStepsGone(plugin.plugin, plugin.version, plugin.steps))
    return [...what, t.errorStepsGoneWhatToDo(gone.map((plugin) => plugin.plugin), stepCount)].join(' ')
  }
  if (code === 'online_switch_failed') {
    const switchDetails = details as OnlineSwitchFailedDetails | null
    return switchDetails ? messages().quality.release.onlineSwitchFailed(switchDetails.releaseNumber, switchDetails.inUseNumber) : backendMessage
  }
  if (code === 'plugin_asks_for_more') {
    const version = (details as PluginAsksForMoreDetails | null)?.version
    return version ? messages().plugins.errorAsksForMore(version) : backendMessage
  }
  if (code !== 'needs_newer_app') return backendMessage
  const { minVersion = null, appVersion = null } = (details as NeedsNewerAppDetails | null) ?? {}
  if (appVersion === null) return backendMessage
  const t = messages().plugins
  return minVersion === null ? t.errorNeedsNewerApp(appVersion) : t.errorNeedsAppVersion(minVersion, appVersion)
}

/**
 * Turns what a Tauri command rejected with into a {@link BackendError}.
 *
 * @example
 * toBackendError({ code: 'not_found', message: 'agent not found' }).code // 'not_found'
 * toBackendError('boom').code // 'internal'
 */
export function toBackendError(rawError: unknown): BackendError {
  if (isRecord(rawError) && typeof rawError.code === 'string' && typeof rawError.message === 'string') {
    const code = rawError.code as BackendErrorCode
    const details = parseBackendErrorDetails(code, rawError.details)
    if (code === 'credit_required') notifyCreditRefusal(details as CreditRequiredDetails | null)
    return new BackendError(code, localizedBackendMessage(code, rawError.message, details), details)
  }
  return new BackendError('internal', typeof rawError === 'string' ? rawError : genericErrorMessage)
}

/**
 * Calls a backend command through the host. Argument keys are camelCase (Tauri converts
 * them to the Rust snake_case parameters).
 *
 * @throws BackendError - with the command's error code
 */
export async function callBackend<Result>(command: string, commandArguments?: Record<string, unknown>): Promise<Result> {
  try {
    return await getHost().invoke<Result>(command, commandArguments)
  } catch (rawError) {
    throw toBackendError(rawError)
  }
}

/**
 * Subscribes to a backend event. Returns an unsubscribe function; in the browser
 * it is a no-op.
 */
export async function listenToBackend<Payload>(eventName: string, onPayload: (payload: Payload) => void): Promise<() => void> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return () => {}
  return getHost().listen<Payload>(eventName, onPayload)
}

/** Creates a channel for per-call progress (e.g. building an agent). */
export function createProgressChannel<Message>(onMessage: (message: Message) => void): Promise<ProgressChannel<Message>> {
  return getHost().createProgressChannel(onMessage)
}
