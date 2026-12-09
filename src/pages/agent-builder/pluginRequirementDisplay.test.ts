import type { PluginRequirement } from '@/api/pluginRequirementTypes'
import { describeApprovalAction, describeRequirementPermissions, describeRequirementRisk, describeRequirementState, splitRequirementSettings, summarizePluginRequirements } from './pluginRequirementDisplay'

function requirement(overrides: Partial<PluginRequirement> = {}): PluginRequirement {
  return {
    name: 'google-maps-scraper',
    displayName: 'Google Maps Scraper',
    description: 'Searches Google Maps',
    usedBySteps: ['Search Google Maps'],
    permissions: { network: true, secrets: false, env: ['GOOGLE_MAPS_LANGUAGE'] },
    needsBrowser: true,
    warning: null,
    installed: false,
    trusted: false,
    trustNotNeeded: true,
    missingConfig: [],
    browserReady: false,
    needsNodeRuntime: true,
    nodeRuntimeReady: true,
    needsSession: false,
    sessionLinked: true,
    ready: false,
    ...overrides,
  }
}

describe('plugin requirement display', () => {
  it('summarizes how many plugins are ready', () => {
    expect(summarizePluginRequirements([requirement(), requirement({ ready: true })])).toBe('This agent needs 2 plugins · 1 ready')
    expect(summarizePluginRequirements([requirement({ ready: true }), requirement({ ready: true })])).toBe('This agent needs 2 plugins · all ready')
    expect(summarizePluginRequirements([requirement()])).toBe('This agent needs 1 plugin · 0 ready')
  })

  it('describes permissions in plain words, naming the secret settings', () => {
    expect(describeRequirementPermissions(requirement())).toEqual([
      'Uses the internet',
      'Settings: GOOGLE_MAPS_LANGUAGE',
      'Opens web pages in a browser (Chromium) on this computer',
    ])
    expect(describeRequirementPermissions(requirement({ needsBrowser: false, permissions: { network: false, secrets: true, env: ['API_TOKEN'] } }))).toEqual([
      'Works without the internet',
      'Asks for secrets or tokens: API_TOKEN',
    ])
  })

  it('lists only real secrets as secrets and the rest as settings', () => {
    const permissions = {
      network: true,
      secrets: true,
      env: ['GOOGLE_MAPS_API_KEY', 'GOOGLE_MAPS_TOOL_MAX_MATRIX_ELEMENTS', 'GOOGLE_MAPS_TOOL_ALLOW_EXPENSIVE_FIELDS'],
      secretEnv: ['GOOGLE_MAPS_API_KEY'],
    }
    expect(splitRequirementSettings(permissions)).toEqual({
      secretNames: ['GOOGLE_MAPS_API_KEY'],
      settingNames: ['GOOGLE_MAPS_TOOL_MAX_MATRIX_ELEMENTS', 'GOOGLE_MAPS_TOOL_ALLOW_EXPENSIVE_FIELDS'],
    })
    expect(describeRequirementPermissions(requirement({ needsBrowser: false, permissions }))).toEqual([
      'Uses the internet',
      'Asks for secrets or tokens: GOOGLE_MAPS_API_KEY',
      'Settings: GOOGLE_MAPS_TOOL_MAX_MATRIX_ELEMENTS, GOOGLE_MAPS_TOOL_ALLOW_EXPENSIVE_FIELDS',
    ])
  })

  it('names no secret when a plugin that may read secrets only has plain settings', () => {
    const permissions = { network: true, secrets: true, env: ['WHATSAPP_WEB_IDLE_MINUTES'], secretEnv: [] }
    expect(describeRequirementPermissions(requirement({ needsBrowser: false, permissions }))).toEqual([
      'Uses the internet',
      'Asks for secrets or tokens',
      'Settings: WHATSAPP_WEB_IDLE_MINUTES',
    ])
  })

  it('treats every setting as a secret for a backend that does not tell them apart', () => {
    const permissions = { network: true, secrets: true, env: ['API_TOKEN', 'API_VERSION'] }
    expect(splitRequirementSettings(permissions)).toEqual({ secretNames: ['API_TOKEN', 'API_VERSION'], settingNames: [] })
  })

  it('describes the risk of an experimental plugin and nothing for an ordinary one', () => {
    expect(describeRequirementRisk(requirement())).toEqual([])
    expect(describeRequirementRisk(requirement({ experimental: true, tosRisk: 'high', riskNote: 'Unofficial clients get numbers banned.' }))).toEqual([
      'Experimental: not fully tested and may stop working.',
      'Terms-of-service risk: High.',
      'Unofficial clients get numbers banned.',
    ])
    expect(describeRequirementRisk(requirement({ riskNote: 'Only a note.' }))).toEqual([])
  })

  it('names the approval and the state by what is still missing', () => {
    expect(describeApprovalAction(requirement())).toBe('Install')
    expect(describeApprovalAction(requirement({ trustNotNeeded: false }))).toBe('Install & trust')
    expect(describeApprovalAction(requirement({ installed: true, trustNotNeeded: false }))).toBe('Trust')
    expect(describeRequirementState(requirement())).toBe('Not installed')
    expect(describeRequirementState(requirement({ installed: true, trustNotNeeded: false }))).toBe('Needs your trust')
    expect(describeRequirementState(requirement({ installed: true, missingConfig: ['A', 'B'] }))).toBe('Needs 2 settings')
    expect(describeRequirementState(requirement({ installed: true }))).toBe('Needs the browser')
    expect(describeRequirementState(requirement({ installed: true, browserReady: true, needsSession: true, sessionLinked: false }))).toBe('Not linked')
    expect(describeRequirementState(requirement({ ready: true }))).toBe('Ready')
  })
})
