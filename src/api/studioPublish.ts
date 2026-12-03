import { callBackend, hasRealBackend } from './client'
import { respondWith } from './sampleBackend/sampleResponse'

/**
 * Publish as API in Graphrt Studio: where the team's agents go (AWS Lambda in the team's
 * region) and whether the signed-in person may publish. The builder server answers
 * `studio_publish_info`; the deploy itself is the desktop's `deploy_agent` with provider `aws`.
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
}

/** The region every Studio API runs in (owner's decision: Singapore). */
export const studioRegion = 'ap-southeast-1'

const sampleInfo = (agentId: string | undefined): StudioPublishInfo => ({
  team: 'insignia',
  provider: 'aws',
  region: studioRegion,
  deploymentName: agentId ? `insignia-${agentId}` : null,
  functionName: agentId ? `graphrt-insignia-${agentId}` : null,
  roleConfigured: true,
  runsKept: 30,
  maxRequestSeconds: 900,
  canPublish: true,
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
    roleConfigured: record.roleConfigured === true,
    runsKept: readRunsKept(record.runsKept),
    maxRequestSeconds: readNumber(record.maxRequestSeconds, 900),
    canPublish: record.canPublish === true,
  }
}

/** Where `agentId` would be published and whether the signed-in person may do it. */
export async function getStudioPublishInfo(agentId?: string): Promise<StudioPublishInfo> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return respondWith(() => sampleInfo(agentId))
  return parseStudioPublishInfo(await callBackend<unknown>('studio_publish_info', agentId ? { agentId } : {}))
}
