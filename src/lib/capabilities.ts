import { hostCan } from '@/host'
import { connectionsTabPath, routePaths } from '@/routes'

/**
 * Capabilities: Connections, Plugins, Skills and Knowledge as the tabs of one area. The pages
 * stay where they were (every link and bookmark keeps working); this says which tabs exist on
 * this host and where "Capabilities" in the sidebar goes.
 */

export type CapabilityKey = 'connections' | 'plugins' | 'skills' | 'knowledge'

export interface CapabilityTab {
  key: CapabilityKey
  path: string
}

const allTabs: readonly CapabilityTab[] = [
  { key: 'plugins', path: routePaths.plugins },
  { key: 'skills', path: routePaths.skills },
  { key: 'knowledge', path: routePaths.knowledge },
  { key: 'connections', path: connectionsTabPath('models') },
]

/**
 * The tabs this host has. The web host (Studio) leaves Knowledge out on purpose: `knowledgeBases` is false
 * there until Studio gets knowledge bases (phase 2), so the page would have nothing to read or write.
 */
export function capabilityTabs(): CapabilityTab[] {
  return allTabs.filter((tab) => tab.key !== 'knowledge' || hostCan('knowledgeBases'))
}

/** Whether an item of the sidebar belongs to the Capabilities area. */
export function isCapabilityKey(key: string | undefined): key is CapabilityKey {
  return key === 'connections' || key === 'plugins' || key === 'skills' || key === 'knowledge'
}

export const lastCapabilityStorageKey = 'graphrt.lastCapability'

/** Remembers the tab the person is on, so "Capabilities" opens it next time. Storage can be unavailable. */
export function rememberCapability(key: CapabilityKey): void {
  try {
    globalThis.localStorage?.setItem(lastCapabilityStorageKey, key)
  } catch {
    // Nothing to remember it with: the next visit opens the first tab.
  }
}

/** Where "Capabilities" goes: the last tab used when this host still has it, else the first tab. */
export function capabilityLandingPath(): string {
  const tabs = capabilityTabs()
  let remembered: string | null = null
  try {
    remembered = globalThis.localStorage?.getItem(lastCapabilityStorageKey) ?? null
  } catch {
    remembered = null
  }
  return (tabs.find((tab) => tab.key === remembered) ?? tabs[0]).path
}
