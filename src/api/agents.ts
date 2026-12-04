import { callBackend, hasRealBackend } from './client'
import { sampleAgentsBackend } from './sampleBackend/agents'
import type { Agent, AgentStatus, AgentVersion } from './types'

/** Agents and their version history. Sample data outside the desktop app. */

export function listAgents(): Promise<Agent[]> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleAgentsBackend.listAgents()
  return callBackend('list_agents')
}

export function getAgent(agentId: string): Promise<Agent> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleAgentsBackend.getAgent(agentId)
  return callBackend('get_agent', { agentId })
}

/**
 * "Start from scratch": makes a task agent with only a start and an end step. It never calls
 * a model, so it works with none connected. The person adds steps in the builder's Nodes view.
 *
 * @param name - The agent's name; blank or null gives "New agent" (string | null)
 * @returns The new agent, a draft at version 1 (Agent)
 */
export function createBlankAgent(name: string | null = null): Promise<Agent> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleAgentsBackend.createBlankAgent(name)
  return callBackend('create_blank_agent', { name })
}

export function renameAgent(agentId: string, name: string): Promise<Agent> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleAgentsBackend.renameAgent(agentId, name)
  return callBackend('rename_agent', { agentId, name })
}

export function setAgentStatus(agentId: string, status: AgentStatus): Promise<Agent> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleAgentsBackend.setAgentStatus(agentId, status)
  return callBackend('set_agent_status', { agentId, status })
}

export function deleteAgent(agentId: string): Promise<void> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleAgentsBackend.deleteAgent(agentId)
  return callBackend('delete_agent', { agentId })
}

export function listAgentVersions(agentId: string): Promise<AgentVersion[]> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleAgentsBackend.listAgentVersions(agentId)
  return callBackend('list_agent_versions', { agentId })
}

export function restoreAgentVersion(agentId: string, version: number): Promise<Agent> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleAgentsBackend.restoreAgentVersion(agentId, version)
  return callBackend('restore_agent_version', { agentId, version })
}
