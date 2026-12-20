import { describe, expect, it } from 'vitest'
import { SAFE_MAX_ITERATIONS, describeAgentTool, readAgentRun, readAgentStepProfile } from './agentStepProfile'

describe('readAgentStepProfile', () => {
  it('names the tools and the approvals in plain words', () => {
    const profile = readAgentStepProfile({
      tools: ['hubspot/search_contacts', 'hubspot/update_contact', { provider: 'mcp:github', name: 'create_issue' }],
      require_approval: ['hubspot/update_contact'],
      max_iterations: 6,
      max_tool_calls_per_turn: 3,
      pii_guard: 'warn',
    })
    expect(profile.tools.map((tool) => `${tool.source} · ${tool.action}`)).toEqual(['HubSpot · Search contacts', 'HubSpot · Update contact', 'GitHub · Create issue'])
    expect(profile.asksBefore.map((tool) => tool.action)).toEqual(['Update contact'])
    expect(profile.asksBeforeEveryTool).toBe(false)
    expect(profile.piiGuard).toBe('warn')
    expect(profile.aboveSafeLimits).toBe(false)
  })

  it('counts a missing or bigger limit as above the safe profile', () => {
    expect(readAgentStepProfile({ tools: ['files/*'] }).maxIterations).toBe(10)
    expect(readAgentStepProfile({ tools: ['files/*'] }).aboveSafeLimits).toBe(true)
    expect(readAgentStepProfile({ tools: ['files/*'], max_iterations: SAFE_MAX_ITERATIONS, max_tool_calls_per_turn: 9 }).aboveSafeLimits).toBe(true)
    // A step without tools makes one call per round: only the rounds count.
    expect(readAgentStepProfile({ max_iterations: 4 }).aboveSafeLimits).toBe(false)
  })

  it('takes the document guard when the step sets none, and asks before everything with *', () => {
    expect(readAgentStepProfile({}, 'block').piiGuard).toBe('block')
    expect(readAgentStepProfile({ pii_guard: 'off' }, 'block').piiGuard).toBe('off')
    expect(readAgentStepProfile({}).piiGuard).toBe('off')
    expect(readAgentStepProfile({ require_approval: '*' }).asksBeforeEveryTool).toBe(true)
  })
})

describe('describeAgentTool', () => {
  it('names a whole plugin without an action', () => {
    expect(describeAgentTool('crm/*')).toEqual({ reference: 'crm/*', source: 'CRM', action: null })
    expect(describeAgentTool('getOrders').action).toBe('Get orders')
  })
})

describe('readAgentRun', () => {
  it('lists the tool calls, why the step stopped and what the personal data check found', () => {
    const view = readAgentRun(
      {
        text: 'Done',
        iterations: 3,
        stopped_reason: 'max_tool_calls',
        tool_calls: [
          { name: 'search_contacts', provider: 'hubspot', tool: 'search_contacts', is_error: false },
          { name: 'update_contact', provider: 'hubspot', tool: 'update_contact', is_error: true },
          'not a call',
        ],
      },
      ['1 email (message 3 (tool))', ''],
    )
    expect(view?.toolCalls.map((call) => [call.label.action, call.failed])).toEqual([
      ['Search contacts', false],
      ['Update contact', true],
    ])
    expect(view?.stop).toBe('max_tool_calls')
    expect(view?.rounds).toBe(3)
    expect(view?.personalData).toEqual(['1 email (message 3 (tool))'])
  })

  it('reads nothing without outputs, and an unknown stop as other', () => {
    expect(readAgentRun(null, [])).toBeNull()
    expect(readAgentRun({ stopped_reason: 'finish:weird' }, [])?.stop).toBe('other')
  })
})
