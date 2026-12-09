import { callBackend, hasRealBackend } from './client'
import { respondWith } from './sampleBackend/sampleResponse'

/**
 * Publish as API in Graphrt Studio: where the team's agents go and whether the signed-in person may
 * publish. There are two places: AWS Lambda in the team's region (`provider: 'aws'`, wakes when
 * called, 15 minutes at most) and Fly.io in the team's own account (`alwaysOn`, keeps running, for
 * Telegram and Slack and long jobs). The builder server answers `studio_publish_info`; the deploy
 * itself is the desktop's `deploy_agent` with provider `aws` or `fly`.
 */
export interface StudioPublishInfo {
  /** The team of this Studio (`insignia`), the prefix of every published name. */
  team: string
  provider: 'aws'
  /** The AWS region the API runs in (`ap-southeast-1`). */
  region: string
  /** The deployment the agent is published as (`insignia-<agent name>`); with an agent only. */
  deploymentName: string | null
  /** The Lambda function name (`graphrt-insignia-<agent name>`); with an agent only. */
  functionName: string | null
  /** The tidy address of the agent (`https://<team>.studio.graphrt.com/api/<name>`) where a front Worker serves it; null otherwise. */
  apiAddress: string | null
  /** The server can publish: its AWS role for the team's APIs is set up. */
  roleConfigured: boolean
  /**
   * How many days calls through the API stay in Runs; null when they are not kept. The server
   * may answer `true` (kept, for the store's 30 days) instead of a number.
   */
  runsKept: number | null
  /** The longest one call may take, in seconds (900 on Lambda). */
  maxRequestSeconds: number
  /** The signed-in person may publish (operator or owner of the team). */
  canPublish: boolean
  /** The second place: a copy that keeps running, in the team's own Fly.io account. */
  alwaysOn: AlwaysOnInfo
  /** This Studio can make schedules: the role EventBridge Scheduler calls the functions with is set up. */
  schedulesAvailable: boolean
}

/** What the wizard needs to offer the always-on place. */
export interface AlwaysOnInfo {
  /** The server can put agents there (the graphrt tools can). */
  available: boolean
  /** The signed-in person may save or replace an access key (the owner of the team). */
  canConnect: boolean
  /** Fly.io: the team saved an access key, and the organization agents are made in (null: the personal one). */
  fly: { connected: boolean; org: string | null }
  /** Google Cloud (Cloud Run): the team saved a service account key; `summary` names the account. */
  googleCloud: { connected: boolean; summary: string | null }
}

/** Where an always-on agent runs: a cloud account of the team, or a machine of its own. */
export type AlwaysOnTarget = 'fly' | 'google_cloud' | 'own_server'

/** Where an agent is published: `on_demand` is AWS Lambda, `always_on` is Fly.io. */
export type StudioPlace = 'on_demand' | 'always_on'

/** Which chat apps have their tokens saved for a chatbot (the tokens never come back). */
export interface ChatAppsStatus {
  telegram: boolean
  slack: boolean
}

/** The tokens the wizard sends; any of them. Slack takes its two together. */
export interface ChatAppsInput {
  telegramToken?: string
  slackBotToken?: string
  slackAppToken?: string
}

/** The region every Studio API runs in (owner's decision: Singapore). */
export const studioRegion = 'ap-southeast-1'

const sampleInfo = (agentId: string | undefined): StudioPublishInfo => ({
  team: 'insignia',
  provider: 'aws',
  region: studioRegion,
  deploymentName: agentId ? `insignia-${agentId}` : null,
  functionName: agentId ? `graphrt-insignia-${agentId}` : null,
  apiAddress: null,
  roleConfigured: true,
  runsKept: 30,
  maxRequestSeconds: 900,
  canPublish: true,
  alwaysOn: { available: true, canConnect: true, fly: { connected: false, org: null }, googleCloud: { connected: false, summary: null } },
  schedulesAvailable: true,
})

function readString(value: unknown): string | null {
  return typeof value === 'string' && value.length > 0 ? value : null
}

function readNumber(value: unknown, fallback: number): number {
  return typeof value === 'number' && Number.isFinite(value) && value > 0 ? value : fallback
}

/** Days kept of `runsKept`: a number as is, `true` as the store's 30 days, anything else as not kept. */
function readRunsKept(value: unknown): number | null {
  if (typeof value === 'number' && Number.isFinite(value) && value > 0) return value
  return value === true ? 30 : null
}

/**
 * Reads an answer of `studio_publish_info`, keeping only the fields of the contract.
 *
 * @throws Error - when the answer is not an object with a team
 */
export function parseStudioPublishInfo(body: unknown): StudioPublishInfo {
  if (typeof body !== 'object' || body === null) throw new Error('The Studio server answered the publish check with something unexpected')
  const record = body as Record<string, unknown>
  const team = readString(record.team)
  if (!team) throw new Error('The Studio server answered the publish check without a team')
  return {
    team,
    provider: 'aws',
    region: readString(record.region) ?? studioRegion,
    deploymentName: readString(record.deploymentName),
    functionName: readString(record.functionName),
    apiAddress: readString(record.apiAddress),
    roleConfigured: record.roleConfigured === true,
    runsKept: readRunsKept(record.runsKept),
    maxRequestSeconds: readNumber(record.maxRequestSeconds, 900),
    canPublish: record.canPublish === true,
    alwaysOn: parseAlwaysOn(record.alwaysOn),
    schedulesAvailable: record.schedulesAvailable === true,
  }
}

/** The always-on part of the answer; a server that does not know it offers no second place. */
function parseAlwaysOn(value: unknown): AlwaysOnInfo {
  const record = asRecord(value)
  const fly = asRecord(record.fly)
  const googleCloud = asRecord(record.googleCloud)
  return {
    available: record.available === true,
    canConnect: record.canConnect === true,
    fly: { connected: fly.connected === true, org: readString(fly.org) },
    googleCloud: { connected: googleCloud.connected === true, summary: readString(googleCloud.summary) },
  }
}

function asRecord(value: unknown): Record<string, unknown> {
  return typeof value === 'object' && value !== null ? (value as Record<string, unknown>) : {}
}

/** Where `agentId` would be published and whether the signed-in person may do it. */
export async function getStudioPublishInfo(agentId?: string): Promise<StudioPublishInfo> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return respondWith(() => sampleInfo(agentId))
  return parseStudioPublishInfo(await callBackend<unknown>('studio_publish_info', agentId ? { agentId } : {}))
}

let sampleFlyConnected = false
let sampleChatApps: ChatAppsStatus = { telegram: false, slack: false }

/** Saves the team's Fly.io access key (the owner only); the server checks it with Fly.io. */
export async function connectFlyAccount(accessToken: string, org: string): Promise<void> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) {
    sampleFlyConnected = accessToken.trim().length > 0
    return respondWith(() => undefined)
  }
  await callBackend<unknown>('connect_fly_account', { accessToken, org: org.trim() || null })
}

/** Saves the team's Google Cloud service account key (the owner only); the server checks it with Google. */
export async function connectGoogleServiceAccount(keyFile: string): Promise<void> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return respondWith(() => undefined)
  await callBackend<unknown>('connect_google_service_account', { keyFile })
}

/** Whether the sample Fly.io account is connected (tests and the sample backend). */
export function sampleFlyAccountConnected(): boolean {
  return sampleFlyConnected
}

export function resetSampleStudioPublish(): void {
  sampleFlyConnected = false
  sampleChatApps = { telegram: false, slack: false }
}

function parseChatApps(body: unknown): ChatAppsStatus {
  const record = typeof body === 'object' && body !== null ? (body as Record<string, unknown>) : {}
  return { telegram: record.telegram === true, slack: record.slack === true }
}

/** Which chat apps have their tokens saved for the chatbot. */
export async function getOnlineChatApps(agentId: string): Promise<ChatAppsStatus> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return respondWith(() => sampleChatApps)
  return parseChatApps(await callBackend<unknown>('get_online_chat_apps', { agentId }))
}

/**
 * Saves tokens for the chatbot's online copy.
 *
 * @throws BackendError - `invalid_input` with a plain sentence for a token that cannot be one
 */
export async function saveOnlineChatApps(agentId: string, input: ChatAppsInput): Promise<ChatAppsStatus> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) {
    sampleChatApps = { telegram: sampleChatApps.telegram || Boolean(input.telegramToken), slack: sampleChatApps.slack || Boolean(input.slackBotToken && input.slackAppToken) }
    return respondWith(() => sampleChatApps)
  }
  return parseChatApps(await callBackend<unknown>('save_online_chat_apps', { agentId, input }))
}

/** Forgets the saved tokens of one chat app of the chatbot. */
export async function forgetOnlineChatApp(agentId: string, app: 'telegram' | 'slack'): Promise<ChatAppsStatus> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) {
    sampleChatApps = { ...sampleChatApps, [app]: false }
    return respondWith(() => sampleChatApps)
  }
  return parseChatApps(await callBackend<unknown>('forget_online_chat_app', { agentId, app }))
}
