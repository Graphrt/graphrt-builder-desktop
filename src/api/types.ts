/**
 * Payloads exchanged with the Rust backend (src-tauri). Mirrors the serde types in
 * `src-tauri/src/storage/models.rs`, `credentials.rs`, `flow.rs`, `engine/mod.rs`
 * and `agent_builder.rs`. Keep both sides in sync when changing a field.
 */
import type { CreditRequiredDetails } from './client'

export type AgentKind = 'task' | 'chatbot' | 'chain' | 'team'
export type AgentStatus = 'draft' | 'tested' | 'active' | 'paused'

export interface Agent {
  id: string
  name: string
  kind: AgentKind
  description: string
  flowYaml: string
  status: AgentStatus
  currentVersion: number
  /** RFC 3339 */
  createdAt: string
  updatedAt: string
}

export interface AgentVersion {
  agentId: string
  version: number
  flowYaml: string
  changeSummary: string
  createdAt: string
}

export type RunTrigger = 'test' | 'manual' | 'schedule'
export type RunStatus = 'running' | 'paused' | 'succeeded' | 'failed' | 'aborted'

export interface Run {
  id: string
  agentId: string
  agentVersion: number
  trigger: RunTrigger
  status: RunStatus
  startedAt: string
  finishedAt: string | null
  outputs: Record<string, unknown> | null
  errorMessage: string | null
  /** The error kind a failed run stopped with (`setup_required`, `timeout`…), null otherwise. */
  errorType: string | null
  /** graphrt PauseReason[] when paused: { frame, node_id, kind, data } */
  pauseReasons: GraphrtPauseReason[] | null
}

export interface GraphrtPauseReason {
  /** graphrt frame of the paused node: `""` at the top level, `each_place[3]` inside an iteration. */
  frame?: string
  node_id: string | null
  kind: string
  data: unknown
  /** Added by the desktop to an approval step with a time limit: when it expires (ISO 8601). */
  expires_at?: string
  /** Added with `expires_at`: `{ kind: 'stop' }` or `{ kind: 'answer', action }`. */
  on_timeout?: unknown
}

/**
 * A graphrt engine event as JSON. `type` is snake_case: run_started, node_started,
 * node_chunk, node_progress, node_retry, node_succeeded, node_failed, node_skipped,
 * node_paused, variable_updated, run_succeeded, run_failed, run_paused, run_aborted…
 * plus the desktop's own `status_changed` and `approval_timed_out`.
 */
export interface GraphrtEvent {
  type: string
  node_id?: string
  [field: string]: unknown
}

export interface RunEventRecord {
  runId: string
  seq: number
  event: GraphrtEvent
  createdAt: string
}

/** Payload of the `run-event` Tauri event. */
export interface RunEventPayload {
  runId: string
  agentId: string
  seq: number
  status: RunStatus
  event: GraphrtEvent
}

export interface RunFilter {
  agentId?: string
  status?: RunStatus
  limit?: number
}

export type MissedRunPolicy = 'run_once' | 'skip'

export interface Trigger {
  id: string
  agentId: string
  /** Cron with seconds, e.g. "0 0 9 * * Mon-Fri" */
  cronExpression: string
  /** IANA zone, e.g. "Asia/Jakarta" */
  timezone: string
  enabled: boolean
  missedRunPolicy: MissedRunPolicy
  inputs: Record<string, unknown>
  lastFiredAt: string | null
  nextFireAt: string | null
  createdAt: string
}

export interface NewTrigger {
  agentId: string
  cronExpression: string
  timezone: string
  missedRunPolicy: MissedRunPolicy
  inputs: Record<string, unknown>
}

export type ModelProvider = 'graphrt' | 'openai' | 'anthropic' | 'gemini' | 'deepseek' | 'azure-openai' | 'bedrock' | 'ollama' | LocalCliProvider

/** A connected Azure OpenAI resource (mirrors the backend's `AzureOpenAiSettings`; the key is never sent). */
export interface AzureOpenAiSettings {
  /** The resource root, e.g. "https://acme.openai.azure.com". */
  endpoint: string
  /** Deployment names, the models steps can pick, in the order people listed them. */
  deployments: string[]
  /** Sent as `api-version` only when set (preview features); null for the v1 API's default. */
  apiVersion: string | null
  /** The deployment of an embedding model knowledge bases can search with; null without one. */
  embeddingDeployment?: string | null
}

/** What the Azure OpenAI card sends to `connect_azure_openai`. A null or blank key keeps the saved one. */
export interface AzureOpenAiInput {
  endpoint: string
  apiKey: string | null
  deployments: string[]
  apiVersion: string | null
  embeddingDeployment?: string | null
}

/** Why Azure refused a connection (mirrors the backend's `AzureProblem`); the card words each kind. */
export type AzureProblem =
  | { kind: 'endpoint_unreachable' }
  | { kind: 'not_azure_open_ai' }
  | { kind: 'key_rejected' }
  | { kind: 'deployment_not_found'; deployment: string }
  | { kind: 'not_a_chat_deployment'; deployment: string }
  | { kind: 'not_an_embedding_deployment'; deployment: string }
  | { kind: 'unexpected'; status: number; message: string; deployment: string | null }

/** Result of `connect_azure_openai`: saved only when `ok`. */
export interface AzureCheck {
  ok: boolean
  problems: AzureProblem[]
  reachableDeployments: string[]
}

/** A connected Amazon Bedrock account (mirrors the backend's `BedrockSettings`; the secret is never sent). */
export interface BedrockSettings {
  /** The AWS region, e.g. "us-east-1". */
  region: string
  /** The access key ID (its secret part stays in the OS credential store). */
  accessKeyId: string
  /** Bedrock model or inference profile IDs, the models steps can pick, in the order people listed them. */
  models: string[]
}

/** What the Amazon Bedrock card sends to `connect_bedrock`. A null or blank secret keeps the saved one. */
export interface BedrockInput {
  region: string
  accessKeyId: string
  secretAccessKey: string | null
  models: string[]
}

/** Why Bedrock refused a connection (mirrors the backend's `BedrockProblem`); the card words each kind. */
export type BedrockProblem =
  | { kind: 'unreachable' }
  | { kind: 'key_rejected' }
  | { kind: 'no_model_access'; model: string; message: string }
  | { kind: 'model_not_found'; model: string; message: string }
  | { kind: 'unexpected'; message: string; model: string | null }

/** Result of `connect_bedrock`: saved only when `ok`. */
export interface BedrockCheck {
  ok: boolean
  problems: BedrockProblem[]
  reachableModels: string[]
}

/** The user's own signed-in command-line tools graphrt can think with (Experimental, opt-in). */
export type LocalCliProvider = 'claude-code-cli' | 'codex-cli' | 'gemini-cli' | 'cursor-cli' | 'copilot-cli' | 'opencode-cli' | 'qwen-code-cli'

/** Whether a local CLI's own status command reports a signed-in account (no usage spent). */
export type LocalCliSignIn = 'signed_in' | 'signed_out' | 'unknown'

/** What graphrt detected about a local CLI provider (mirrors the backend's `LocalCliStatus`). */
export interface LocalCliStatus {
  /** The user turned it on in graphrt (opt-in). */
  enabled: boolean
  /** The binary was found on this computer. */
  installed: boolean
  /** E.g. "2.1.330 (Claude Code)" or "codex-cli 0.142.2". */
  version: string | null
  /** Why the found binary does not work (its `--version` failed), in plain words; null when it does. */
  problem: string | null
  /** Resolved binary path. */
  path: string | null
  signIn: LocalCliSignIn
  /** Docs page explaining how to install it. */
  installUrl: string
  /** Claude Code: its own settings send calls to a gateway although a Claude plan is signed in too. */
  planBehindGateway?: boolean
  /** The user chose that plan over the gateway for the calls graphrt starts (off by default). */
  usesOwnPlan?: boolean
}

export interface ProviderStatus {
  provider: ModelProvider
  /** Keyed providers: a stored key. Ollama: always. Local CLIs: turned on and installed. */
  configured: boolean
  baseUrl: string | null
  /** Azure OpenAI once connected: its endpoint and deployments; null for the others. */
  azureOpenai?: AzureOpenAiSettings | null
  /** Amazon Bedrock once connected: its region, access key ID and models; null for the others. */
  bedrock?: BedrockSettings | null
  /** Detection details for the local CLI providers; null for the others. */
  localCli: LocalCliStatus | null
}

/** Result of `check_local_cli`: one tiny prompt run through the CLI. */
export interface LocalCliCheckResult {
  ok: boolean
  /** Plain language, e.g. "Claude Code answered in 2.1 s". */
  message: string
}

/** What `check_ollama` found: the server answered, the app is there but silent, or neither. */
export type OllamaState = 'running' | 'installed_not_running' | 'not_found'

/** Result of `check_ollama`: an honest look at Ollama on this computer (mirrors the backend's `OllamaCheck`). */
export interface OllamaCheck {
  state: OllamaState
  /** The address that was asked, e.g. "http://localhost:11434". */
  baseUrl: string
  /** Downloaded models agents can think with (no embedding models); empty unless Ollama is running. */
  models: string[]
}

/** What the user picked on the first-launch Welcome screen. */
export type WelcomeChoice = LocalCliProvider | 'ollama' | 'api-key' | 'skip'

/** Providers with an install / download page graphrt can open in the browser. */
export type InstallableModelProvider = LocalCliProvider | 'ollama'

export interface ModelChoice {
  provider: ModelProvider
  name: string
}

export interface FlowStep {
  id: string
  nodeType: string
  title: string
  detail: string
  needsApproval: boolean
  depth: number
}

export interface FlowInput {
  name: string
  label: string
  required: boolean
  /** The start variable's graphrt `type` (`text-input`, `paragraph`, `select`, `number`, `checkbox`, `json`…). */
  inputType?: string
  /** Choices of a `select` input. */
  options?: string[]
  /** The workflow's `default`, if any. */
  defaultValue?: unknown
  /** The variable's JSON schema, when the workflow gives one (the columns of a list input). */
  schema?: unknown
}

/** A value the workflow reads from `env.<name>` (API keys, tokens, account ids). */
export interface FlowEnvVar {
  name: string
  description: string | null
  /** Declared with `type: secret` (masked in logs and events). */
  isSecret: boolean
  /** The document has a default, so setting it is optional. */
  hasDefault: boolean
}

export interface FlowSummary {
  steps: FlowStep[]
  inputs: FlowInput[]
  modelProviders: string[]
  env: FlowEnvVar[]
}

/** Status of one `env.*` value an agent needs. The value itself is never sent to the UI. */
export interface WorkflowSecretStatus {
  name: string
  description: string | null
  isSecret: boolean
  /** No default in the workflow, so runs cannot start until it is set. */
  required: boolean
  configured: boolean
}

export interface BuildRequest {
  description: string
  kind: AgentKind | null
  /** Absolute paths of example files (the role the builder decided or the person chose) from the New agent page; only their structure reaches the model. */
  exampleFiles?: string[]
  /** Files only the builder reads, for background (a CV, a proposal template); a shortened text with personal details masked reaches the model. */
  contextFiles?: string[]
  /** Files the running agent looks things up in; they are indexed into a knowledge base of the agent, never put in a prompt. */
  knowledgeFiles?: string[]
  /** The results the person wants for the example input; the agent is run on `exampleFiles` and improved until what it makes matches them. */
  expectedFiles?: string[]
  /** The build mode picked on the New agent page (`listBuildModes`); absent is the default mode. */
  mode?: string
}

/** What a build of one mode costs, in rupiah: the low and the high end. */
export interface BuildModeEstimate {
  withExampleFiles: [number, number]
  withoutExampleFiles: [number, number]
}

/** One build mode the New agent page offers: `good` (Claude drafts and repairs) or `economy` (cheaper Gemini models). */
export interface BuildModeOption {
  id: string
  estimateIdr: BuildModeEstimate
}

/** The build modes on offer; `modes` is empty when there is nothing to choose (the page then shows no choice). */
export interface BuildModes {
  default: string
  modes: BuildModeOption[]
}

/** What an attached file is for: the shape of the job's input, background for the builder, or knowledge for the running agent. */
export type FileRole = 'example' | 'context' | 'knowledge' | 'expected'

/** Why the app picked a role for a file (or why it asks); the screen words it. */
export type FileRoleReason =
  | 'only_role'
  | 'usual_example'
  | 'job_says_example'
  | 'job_says_knowledge'
  | 'job_says_context'
  | 'name_says_knowledge'
  | 'name_says_context'
  | 'name_says_expected'
  | 'conflicting'
  | 'unclear'

/** The builder's answer for one attached file; `role` is null when the person has to choose. */
export interface FileRoleSuggestion {
  path: string
  name: string
  role: FileRole | null
  reason: FileRoleReason
  /** The roles this file's type may have, the suggested one first. */
  allowed: FileRole[]
}

export type BuildStage = 'understanding' | 'drafting' | 'checking' | 'repairing' | 'done'

/** What the model has written so far, sent while it drafts (several times a second). */
export interface DraftPreview {
  /** The model's plain-language opening (what the agent does / what changed), growing as it streams. */
  explanation: string
  /** Titles of the steps written so far, in order (from the partial workflow document). */
  stepTitles: string[]
  /** Output tokens so far (the provider's count when it reports one, otherwise an estimate). */
  outputTokens: number
}

export interface BuildProgress {
  stage: BuildStage
  message: string
  /** Present while the model is writing a draft (stage `drafting` or `repairing`). */
  draft?: DraftPreview | null
  /** A step Graphrt Credit asks to confirm: the build waits for the person's answer in the credit dialog. */
  credit?: CreditRequiredDetails | null
  /** Set on the last update of a build that asked first: the agent has no steps yet and its chat holds the question. */
  asksFirst?: boolean | null
  /** What the build has spent on models so far against its limit (new agents only). */
  spend?: BuildSpendNotice | null
}

/** The rupiah a build has spent against its limit, and the question while it waits to spend more. */
export interface BuildSpendNotice {
  spentIdr: number
  limitIdr: number
  /** Present while the build waits for a yes to pass `aboveIdr` (answered with `answerBuildSpend`). */
  question?: { id: string; uptoIdr: number; aboveIdr: number } | null
}

/**
 * Who wrote a chat request to the builder. Only a request the person typed may reach the plugin search on the
 * Graphrt marketplace; one the app wrote ("Fix it in chat" and the other prefilled requests) is matched on this
 * computer. The backend reads a missing value as `generated`.
 */
export type RequestOrigin = 'typed' | 'generated'

export interface RevisionResult {
  agent: Agent
  summary: string
  changedStepIds: string[]
  /** The model's own words about the change ("I replaced the Maps search with…"); may be empty. */
  explanation: string
  /** The files of the agent's project the change touched; absent or empty for an agent that is one document. */
  changedFiles?: { path: string; change: 'added' | 'changed' | 'removed' }[]
}

/**
 * The builder's reply to a change the user stopped (same words as the desktop backend, which
 * stores it in English). Shown through `describeStoppedReply`.
 */
export const stoppedReplyText = 'Stopped by you'

/** One saved message of an agent's builder chat (mirrors `storage::models::BuilderMessage`). */
export interface BuilderMessage {
  id: string
  agentId: string
  /** `user`: a change request · `builder`: a reply (a finished change, a restore, or why a change failed). */
  role: 'user' | 'builder'
  /** The request, the change summary, or the error message of a failed change. */
  text: string
  /** The model's own words about the change; null when it said nothing. */
  explanation: string | null
  status: 'done' | 'failed'
  versionBefore: number | null
  versionAfter: number | null
  changedStepIds: string[]
  /** The files and pictures that came with the request (names only; absent on old messages). */
  attachments?: ChatAttachmentNote[]
  createdAt: string
}

/** What kind of file came with a builder chat request. */
export type ChatAttachmentKind = 'picture' | 'document'

/** A file or picture that came with a builder chat request (mirrors `storage::models::ChatAttachmentNote`). */
export interface ChatAttachmentNote {
  name: string
  kind: ChatAttachmentKind
}

/** A picture pasted from the clipboard, sent with its bytes (it has no path). */
export interface PastedPicture {
  /** The name the chip shows, e.g. "Pasted picture.png". */
  name: string
  dataBase64: string
}

/** Files chosen for one builder chat message: paths from the dialog or a drop, and pasted pictures. */
export interface ChatAttachments {
  paths: string[]
  pastedPictures: PastedPicture[]
}

/** Why a file cannot go with a builder chat message (mirrors `agent_builder::chat_files::ChatFileProblem`). */
export type ChatFileProblem =
  | 'not_a_file'
  | 'unreadable'
  | 'empty'
  | 'too_large'
  | 'unsupported_kind'
  | 'unsupported_picture'
  | 'picture_too_large'
  | 'no_readable_text'
  | 'model_sees_no_pictures'
  | 'too_many'
  | 'too_many_pictures'

/** What happened to one file when it was attached (mirrors `agent_builder::chat_files::ChatFileOutcome`). */
export interface ChatFileOutcome {
  name: string
  kind: ChatAttachmentKind | null
  sizeBytes: number
  /** A small copy of a picture, as a data URL. */
  thumbnail: string | null
  problem: ChatFileProblem | null
  /** The builder's model, when it cannot look at pictures. */
  model: string | null
}

/** Error returned by every command: `{ code, message }`. */
export type BackendErrorCode =
  | 'not_found'
  | 'invalid_input'
  | 'database'
  | 'credentials'
  /** The system keyring cannot keep secrets right now (Linux only); `details.reason` says why. */
  | 'credential_store_unavailable'
  | 'missing_credentials'
  /** start_run: the workflow uses plugins that are not installed, trusted or set up yet. */
  | 'missing_plugins'
  /** resume_run: an installed plugin's version no longer has steps the paused run uses (`details.plugins`). */
  | 'plugin_steps_gone'
  | 'workflow'
  /** build_agent / revise_agent: the model did not write a working agent after every repair (`details.problem`). */
  | 'draft_not_valid'
  | 'model'
  | 'schedule'
  | 'serialization'
  | 'internal'
  /** The action would replace something without the user's OK (e.g. a sideloaded plugin over a catalog one). */
  | 'conflict'
  /** save_agent_graph: the agent moved on since the edit started (`details.latestVersion`). */
  | 'version_conflict'
  /** save_agent_graph: the builder is changing the agent right now. */
  | 'builder_busy'
  /** save_agent_graph: the edited graph has blocking problems (`details.problems`). */
  | 'invalid_graph'
  /** revise_agent: the user stopped the change ("Stop the builder"); nothing was saved. */
  | 'stopped'
  /** install / update / sideload: the plugin needs a newer version of the app (`details.minVersion`). */
  | 'needs_newer_app'
  /** install / update / install a version: the package asks for more than was approved; nothing was installed (`details.requested` is everything it asks for). */
  | 'plugin_asks_for_more'
  /** run_plugin_action: the plugin's step failed; `details.kind` is the plugin's error kind (`setup_required`…). */
  | 'plugin_step_failed'
  /** check / review / deploy / export: only a release goes online, and the agent has none yet. */
  | 'needs_release'
  /** use_agent_release: the online copy could not switch, so nothing changed (`details.releaseNumber`, `details.inUseNumber`). */
  | 'online_switch_failed'
  /** deploy / manage on Google Cloud: the provider refused; `details` explains it with a fix (`DeployProblem`). */
  | 'deploy_failed'
  /** A model call through Graphrt Credit was refused: not enough credit, or a step to confirm (`details.reason`). */
  | 'credit_required'
