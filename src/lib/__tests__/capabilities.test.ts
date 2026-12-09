import { capabilityLandingPath, capabilityTabs, isCapabilityKey, lastCapabilityStorageKey, rememberCapability } from '@/lib/capabilities'
import { setHostKindForTests } from '@/host'
import { routePaths } from '@/routes'

afterEach(() => {
  setHostKindForTests(null)
  window.localStorage.removeItem(lastCapabilityStorageKey)
})

describe('capabilities', () => {
  it('has Plugins, Skills, Knowledge and Connections where they always were', () => {
    expect(capabilityTabs().map((tab) => tab.path)).toEqual([routePaths.plugins, routePaths.skills, routePaths.knowledge, '/connections/models'])
  })

  it('has the Knowledge tab in Studio too, which keeps the team\'s knowledge on its server', () => {
    setHostKindForTests('web')
    expect(capabilityTabs().map((tab) => tab.key)).toEqual(['plugins', 'skills', 'knowledge', 'connections'])
  })

  it('opens Plugins at first and the last tab used after that', () => {
    expect(capabilityLandingPath()).toBe(routePaths.plugins)
    rememberCapability('connections')
    expect(capabilityLandingPath()).toBe('/connections/models')
    rememberCapability('knowledge')
    setHostKindForTests('web')
    // Studio has the Knowledge tab, so the page last used opens there as well.
    expect(capabilityLandingPath()).toBe(routePaths.knowledge)
  })

  it('knows which sidebar items belong to the area', () => {
    expect(['plugins', 'skills', 'knowledge', 'connections'].every((key) => isCapabilityKey(key))).toBe(true)
    expect(['home', 'settings', undefined].some((key) => isCapabilityKey(key))).toBe(false)
  })
})
