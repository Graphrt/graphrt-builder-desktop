import type { SpendingLimit } from './abilitiesTypes'
import { messages } from '@/i18n'
/**
 * "Put it online" shapes, mirroring `src-tauri/src/deploy` (serde camelCase). Secrets never
 * appear here except `DeployOutcome.apiKey`, which is shown once and then only in the keychain.
 */

export type DeployProvider = 'fly' | 'google_cloud' | 'aws' | 'azure' | 'kubernetes'

export const deployProviderNames: Record<DeployProvider, string> = {
  fly: 'Fly.io',
  google_cloud: 'Google Cloud',
  aws: 'AWS',
  azure: 'Microsoft Azure',
  kubernetes: 'Kubernetes',
}

/** The place each provider runs agents, in people's words (mirrors `place_name` in `src-tauri/src/deploy`). */
export const deployPlaceNames: Record<DeployProvider, string> = { ...deployProviderNames, aws: 'AWS Lambda' }

/**
 * Why online deploy can't be used yet (mirrors `NOT_AVAILABLE_MESSAGE` in `src-tauri/src/deploy`):
 * no graphrt release with `deploy --direct` and its server image is pinned in this app build.
 */
export function onlineDeployNotAvailableMessage(): string {
  return messages().deploy.notAvailable
}

/**
 * Why the chat page and the phone page can't be turned on with the installed graphrt tools
 * (mirrors `ONLINE_FEATURES_NEED_NEWER_TOOLS` in `src-tauri/src/deploy`).
 */
export function onlineFeaturesNeedNewerToolsMessage(): string {
  return messages().deploy.sharing.needNewerTools
}

/** `not_available`: this app build pins no graphrt release yet. */
export type CliStatus = 'not_available' | 'not_installed' | 'installing' | 'installed'

export interface CliInfo {
  status: CliStatus
  version: string | null
  downloadSizeBytes: number | null
  /** The installed tools can turn on the chat page and the phone page (false until installed, and for older tools). */
  onlineFeatures: boolean
}

export interface DeployAccount {
  provider: DeployProvider
  displayName: string
  connected: boolean
  /** Non-secret, e.g. "Signed in as ana@acme.com". */
  summary: string | null
  /** Agents can be put online with it with this app's graphrt tools (Fly.io; Google Cloud with tools that know Cloud Run). */
  canDeploy: boolean
  usedByAgents: string[]
}

/** What a Connect dialog sends; files are paths (dropped or picked), read by the backend. Google Cloud is signed in to with Google instead (`signInGoogleCloud`). */
export type DeployAccountInput =
  | { provider: 'fly'; accessToken: string }
  | { provider: 'aws'; accessKeyId: string; secretAccessKey: string; sessionToken?: string | null }
  | { provider: 'azure'; tenantId: string; clientId: string; certificatePath?: string | null; clientSecret?: string | null }
  | { provider: 'kubernetes'; kubeconfigPath: string; context?: string | null }

export type CompatibilityLevel = 'blocker' | 'info' | 'ok'

export type CompatibilityFix =
  | { kind: 'switch_model'; fromProvider: string; toProvider: string; toProviderName: string }
  | { kind: 'switch_whats_app_to_cloud' }

export interface CompatibilityItem {
  id: string
  level: CompatibilityLevel
  title: string
  detail: string
  fix: CompatibilityFix | null
  fixLabel: string | null
}

export interface CompatibilityReport {
  ready: boolean
  items: CompatibilityItem[]
}

export type DeployMode = 'always_on' | 'scale_to_zero'
export type ServerArea = 'asia' | 'europe' | 'us'

/** Google Cloud: the project and the Cloud Run region an agent runs in. */
export interface CloudPlace {
  project: string
  region: string
}

/** Whether billing is on for a project (`unknown`: the account may not read it). */
export type BillingState = 'enabled' | 'disabled' | 'unknown'

/** One project of the signed-in Google account. */
export interface GoogleProject {
  id: string
  name: string
  billing: BillingState
}

/** Google Cloud console pages the screens open for a project. */
export type GoogleConsolePage = 'billing' | 'permissions' | 'org_policies' | 'create_project' | 'pricing'

/** What the person can do about a refusal of the provider. */
export type DeployFix = { kind: 'open_page'; url: string } | { kind: 'sign_in_again' } | { kind: 'connect_again'; provider: DeployProvider }

/** An AWS profile of this computer (`~/.aws`), never its keys. */
export interface AwsProfile {
  name: string
  region: string | null
  /** It holds an access key the app can use (not SSO or a role to assume). */
  hasKeys: boolean
}

/** `deploy_failed`: the provider refused, explained (mirrors `DeployProblem` in `src-tauri/src/deploy/google_cloud.rs`). */
export interface DeployProblem {
  provider: DeployProvider
  /** The graphrt tools' error code, e.g. `billing_disabled`. */
  kind: string
  /** Plain English (shown when the kind has no wording of its own). */
  message: string
  /** The tools' own message, for Details. */
  technical: string
  project: string | null
  /** The Google API that is off (`api_disabled`). */
  service: string | null
  /** The role to ask for (`permission_denied`). */
  role: string | null
  fix: DeployFix | null
}

export interface KeyToCopy {
  friendlyName: string
  purpose: string
  isSaved: boolean
  envName: string
}

/** Who may use the chat page: anyone with the link (within the server's limits), or holders of the access key. */
export type ChatAudience = 'guests' | 'key'

/** What an online agent offers to browsers and phones. Everything is off by default. */
export interface OnlineFeatures {
  /** A chat page, and a chat bubble for a website. */
  chat: boolean
  chatAudience: ChatAudience
  /** The website that may show the chat bubble. */
  embedSite: string | null
  /** The page for a phone: runs, and requests that wait for a person. */
  phone: boolean
  /** Notifications on the phone when a run fails or waits for a person. */
  notifications: boolean
  /** The email address notification services may write to. */
  notifyEmail: string | null
  /** Requests whose time ran out answer themselves as the agent says. */
  answerWhenTimeRunsOut: boolean
  /** Customers talk to the chatbot on WhatsApp Business (its values come from the WhatsApp step). */
  whatsapp: boolean
  /** People talk to the chatbot in Microsoft Teams (its values come from the Teams step). */
  teams: boolean
  /** People talk to the chatbot on Telegram (its bot token is saved with the agent); only where the copy keeps running. */
  telegram: boolean
  /** People talk to the chatbot in Slack: Socket Mode with two tokens where the copy keeps running, the Events API (bot token and signing secret) on AWS. */
  slack: boolean
  /** The agent runs by itself at these times (published to AWS only). */
  schedules: OnlineSchedule[]
}

/** One time the online agent runs by itself. Keep in sync with `OnlineSchedule` in `src-tauri/src/deploy/schedule.rs`. */
export interface OnlineSchedule {
  /** Letters, digits, - and _ (up to 40). */
  name: string
  /** A cron expression with seconds first, as the local Schedule screen takes it (`0 0 9 * * Mon-Fri`). */
  cron: string
  /** IANA time zone of the expression. */
  timezone: string
  /** The agent's inputs for every run. */
  inputs: Record<string, unknown>
}


export const noOnlineFeatures: OnlineFeatures = { chat: false, chatAudience: 'guests', embedSite: null, phone: false, notifications: false, notifyEmail: null, answerWhenTimeRunsOut: false, whatsapp: false, teams: false, telegram: false, slack: false, schedules: [] }

/**
 * An online agent, a server connected in "My own server", or this computer itself (Settings >
 * Phone access: only pairing phones applies to it).
 */
export type OnlineTarget = { kind: 'agent'; agentId: string } | { kind: 'server'; serverId: string } | { kind: 'computer' }

export interface LiveChat {
  /** `guests`, `key`, `users` (signed-in users) or `open` (a server without an access key). */
  audience: string
  link: string
  /** The one line that adds the chat bubble to a website. */
  widgetSnippet: string
  keepsConversations: boolean
}

export interface LivePhone {
  link: string
  canPair: boolean
  approvals: boolean
  answersWhenTimeRunsOut: boolean
  notifications: boolean
}

/** What a server offers right now, asked from the server itself. */
export interface LiveFeatures {
  reachable: boolean
  problem: string | null
  chat: LiveChat | null
  phone: LivePhone | null
}

export interface PairedDevice {
  id: string
  name: string
  pairedAtMs: number | null
  lastUsedAtMs: number | null
  /** Its pairing code is kept on this computer and can be shown again. */
  canShowCode: boolean
}

/** A pairing code. `link` is the phone's key: show it only when asked for. */
export interface DevicePairing {
  deviceId: string
  deviceName: string
  link: string
}

/** The `docker run` an IT team starts the agent with. */
export interface OwnServerInstructions {
  command: string
  /** The chosen pages need a graphrt newer than this version; null when none is on. */
  needsGraphrtNewerThan: string | null
  chatAddress: string | null
  phoneAddress: string | null
  /** The callback URL to enter in the Meta app, for a chatbot on WhatsApp Business. */
  whatsappWebhook: string | null
  /** The messaging endpoint to enter in the Azure Bot, for a chatbot in Teams. */
  teamsEndpoint: string | null
  /** The settings the agent and its helpers read, which the server names for the agent file (GRAPHRT_BUNDLE_ENV). */
  bundleEnv: string[]
  /** Those of `bundleEnv` the server counts as its credentials, also allowed by name in the command. */
  bundleEnvCredentials: string[]
}

export interface DeployReview {
  provider: DeployProvider
  providerConnected: boolean
  canDeploy: boolean
  deploymentName: string
  expectedAddress: string
  keys: KeyToCopy[]
  cli: CliInfo
  mode: DeployMode
  area: ServerArea
  /** The `--image` of the last deploy (Advanced); null: graphrt's own image. */
  image: string | null
  /** The chat page and phone page choices of the online copy. */
  features: OnlineFeatures
  /** Google Cloud: the project and region it is (or was last) online in. */
  cloudPlace: CloudPlace | null
  /** AWS: the region it is (or was last) online in. */
  region: string | null
  /** The phone page, notifications and channels can go online with this provider (AWS Lambda needs newer graphrt tools for them). */
  storeFeatures: boolean
  /** What of the agent's abilities goes online with it. */
  goesWith: GoesWith
  /** What of the agent a server image must be able to run (Advanced: Server image). */
  imageNeeds: ImageNeeds
}

/** An ability that only recent graphrt servers run. */
export type ImageFeature = 'helpers' | 'spending_limit' | 'memory' | 'knowledge'

/** What the agent file needs from the server image it runs on. */
export interface ImageNeeds {
  features: ImageFeature[]
  /** The graphrt version the agent file is written for; null when no release is pinned. */
  version: string | null
}

/** The agent's abilities that go online with it (Review). */
export interface GoesWith {
  /** Names of the helper agents its agent file carries. */
  helpers: string[]
  /** The spending limit the online copy keeps; null without one or with tools that cannot carry it. */
  spending: SpendingLimit | null
  /** The money part of its limit stays on this computer; the token part (`spending`) goes. */
  moneyLimitStays: boolean
  /** It has a spending limit and none of it goes: online runs have no limit. */
  limitStaysHere: boolean
  /** The agent (or a helper) remembers people. */
  remembers: boolean
  /** Whether this provider keeps what it remembers; null when the tools do not say. */
  memoryKept: boolean | null
}

/** Where a published agent runs: dev to try a version, prod for the people who use it. */
export type DeployEnvironment = 'dev' | 'prod'

/** One key an agent needs and where dev and prod get it from (never the value). */
export interface EnvironmentKey {
  /** The variable the online agent reads, such as `OPENAI_API_KEY`. */
  envName: string
  friendlyName: string
  purpose: string
  /** The team saved a value that both environments use unless they have their own. */
  sharedSaved: boolean
  devOwn: boolean
  prodOwn: boolean
}

export interface DeployOptions {
  provider: DeployProvider
  mode: DeployMode
  area: ServerArea
  /** Advanced: another image running `graphrt serve`; null or empty: graphrt's own image. */
  image?: string | null
  /** The chat page, the phone page and what goes with them; absent: all off. */
  features?: OnlineFeatures
  /** Google Cloud: the project and region (required there). */
  cloudPlace?: CloudPlace | null
  /** AWS: the region (required there). */
  region?: string | null
  /** Where it goes; absent: prod. Studio publishes to dev. */
  environment?: DeployEnvironment
}

export type DeploymentStatus = 'deploying' | 'working' | 'paused' | 'needs_attention' | 'failed'

export interface DeploymentRecord {
  agentId: string
  /** Absent in answers of older backends: prod. */
  environment?: DeployEnvironment
  provider: DeployProvider
  deploymentName: string
  app: string | null
  url: string | null
  region: string | null
  mode: DeployMode
  deployedVersionLabel: string | null
  deployedAgentVersion: number | null
  /** The server image the online version runs; null when not known (put online before it was kept). */
  runtimeImage?: string | null
  /** The graphrt version that image runs; null when not known, never guessed. */
  runtimeVersion?: string | null
  status: DeploymentStatus
  statusMessage: string | null
  statusCheckedAt: string | null
  createdAt: string
  updatedAt: string
}

export interface DeploymentView {
  deployment: DeploymentRecord
  providerName: string
  area: ServerArea | null
  hasChanges: boolean
  agentVersion: number
  hasApiKey: boolean
  /** What the online copy was last put online with. */
  features: OnlineFeatures
  /** Google Cloud: the project and region it is online in. */
  place: CloudPlace | null
  /** How the graphrt it runs compares with this app's tools ("Update"). */
  runtime: RuntimeState
}

/** How the graphrt of an online agent compares with the graphrt tools of this app. */
export type RuntimeState =
  | { kind: 'current'; version: string }
  | { kind: 'older'; online: string; available: string }
  | { kind: 'unknown'; available: string }
  | { kind: 'own_image'; image: string; version: string | null }
  | { kind: 'no_tools' }

/** One change of a newer graphrt that matters to the agent, said before the update. */
export type UpgradeNotice =
  | { kind: 'tools_will_ask'; since: string; tools: string[] }
  | { kind: 'signed_paused_runs'; since: string }

/** What "Update" would do. */
export interface RuntimeUpdatePlan {
  state: RuntimeState
  /** The version label the update goes online as. */
  versionLabel: string
  notices: UpgradeNotice[]
  /** The agent file that is online was not kept: it is made again from the version online. */
  madeAgain: boolean
}

export type RuntimeUpdateOutcome =
  | { kind: 'updated'; from: string | null; to: string }
  | { kind: 'kept_old'; message: string }
  | { kind: 'rolled_back'; message: string }
  | { kind: 'roll_back_failed'; message: string }

export interface RuntimeUpdateResult {
  outcome: RuntimeUpdateOutcome
  view: DeploymentView
}

export interface DeployOutcome {
  view: DeploymentView
  /** Shown once on the first deploy; null on later ones (the saved key keeps working). */
  apiKey: string | null
  /** The name to call: `POST {url}/v1/workflows/{workflow}/runs`. */
  workflow: string | null
  /** For an agent that remembers people: whether the online copy keeps what it remembers; null when it does not remember or the tools do not say. */
  memoryKept: boolean | null
  /** It remembers people, the tools say where memory is kept, but the result did not say whether this copy keeps it. */
  memoryUnconfirmed: boolean
  /** Telegram is on but the deploy could not tell Telegram where the agent is (why); null when it did, or Telegram is off. */
  telegramWebhookError: string | null
}

/** "Make a new key": shown once; the old key stops working. */
export interface RotatedApiKey {
  view: DeploymentView
  apiKey: string
  /** The new key works but the online copy didn't restart cleanly (plain sentence). */
  problem: string | null
}

/** One API key of an online agent: its name, never the key. */
export interface NamedApiKey {
  name: string
  /** The key of an agent put online before keys had names (called `default`). */
  legacy: boolean
  /** This app still has the key, so Runs can use it. */
  saved: boolean
}

/** The keys of an online agent. `supported` is false when it can have one key only. */
export interface NamedApiKeys {
  supported: boolean
  keys: NamedApiKey[]
}

/** "Add a key": shown once. */
export interface NewNamedApiKey {
  name: string
  apiKey: string
  keys: NamedApiKey[]
}

export interface DeployedVersion {
  label: string
  agentVersion: number
  changeSummary: string
  deployedAt: string
  isCurrent: boolean
  /** The graphrt this version runs, when it was kept. */
  runtimeImage?: string | null
  runtimeVersion?: string | null
}

export type ManageAction =
  | { action: 'status' }
  | { action: 'list_versions' }
  | { action: 'rollback'; version: string }
  | { action: 'pause' }
  | { action: 'resume' }
  | { action: 'remove' }

export type DeployStep = 'preparing' | 'secrets' | 'starting' | 'checking'
export type StepStatus = 'running' | 'done' | 'failed'

export type DeployEvent =
  | { kind: 'step'; agentId: string; step: DeployStep; status: StepStatus; message: string | null }
  | { kind: 'log'; agentId: string; line: string }

export interface CloudRun {
  id: string
  workflow: string | null
  status: string
  startedAt: string | null
  finishedAt: string | null
  error: string | null
  /** graphrt's kind of error: `limit_exceeded` for a run stopped at its token or money limit. */
  errorType: string | null
}

export interface OnlineRun {
  agentId: string | null
  sourceName: string
  place: string
  run: CloudRun
}

export interface OnlineRuns {
  runs: OnlineRun[]
  problems: string[]
}

export interface OwnServer {
  id: string
  name: string
  url: string
  createdAt: string
}

export interface HealthCheck {
  healthy: boolean
  message: string
}

export interface OwnServerView {
  server: OwnServer
  health: HealthCheck | null
  /** The server image of the graphrt this app's tools put online, for the IT team to move to. */
  newestImage?: string | null
}

/** Provider pages the app may open (fixed addresses in the backend). */
export type DeployLink = 'fly_tokens' | 'fly_pricing' | 'aws_access_keys' | 'aws_iam_policy' | 'aws_create_user' | 'aws_pricing' | 'aws_regions' | 'azure_app_registrations'
