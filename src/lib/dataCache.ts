/**
 * A small cache of lists the screens read often (agents, runs…), so a screen shows what it
 * had a moment ago while the fresh answer loads (stale-while-revalidate).
 *
 * It is only on in Graphrt Studio (the browser), where a request crosses the network; the
 * desktop app reads its own computer and answers fast. Every entry is tagged with who it was
 * read for (person, team, role). An entry is only handed back to the same person in the same
 * team and role, and all entries go away when the person signs out or the session changes.
 * Entries live in memory and in `sessionStorage` (they survive a reload, and the browser drops
 * them when the tab closes).
 */
import { getHost } from '@/host'
import { lastStudioSession, onStudioSessionChanged } from '@/host/webSession'

const storagePrefix = 'graphrt.ui-cache.v1:'

interface CacheEntry {
  scope: string
  value: unknown
}

const memoryEntries = new Map<string, CacheEntry>()
let isListeningToSession = false
let stopListeningToSession: (() => void) | null = null

/** Who the cache serves right now: person, team and role. Null when nobody is signed in or the host is not Studio. */
function currentScope(): string | null {
  if (getHost().kind !== 'web') return null
  const session = lastStudioSession()
  if (!session?.signedIn || !session.user) return null
  return JSON.stringify([session.user.email, session.team ?? '', session.role ?? ''])
}

function safeStorage(): Storage | null {
  try {
    return window.sessionStorage
  } catch {
    return null
  }
}

function storageKeys(storage: Storage): string[] {
  const keys: string[] = []
  for (let index = 0; index < storage.length; index += 1) {
    const key = storage.key(index)
    if (key?.startsWith(storagePrefix)) keys.push(key)
  }
  return keys
}

/** Drops every entry that was not read for the current person, team and role (all of them when signed out). */
function purgeOtherScopes(): void {
  const scope = currentScope()
  for (const [key, entry] of memoryEntries) if (entry.scope !== scope) memoryEntries.delete(key)
  const storage = safeStorage()
  if (!storage) return
  for (const storageKey of storageKeys(storage)) {
    try {
      const stored: unknown = JSON.parse(storage.getItem(storageKey) ?? 'null')
      const storedScope = typeof stored === 'object' && stored !== null ? (stored as Partial<CacheEntry>).scope : undefined
      if (storedScope !== scope) storage.removeItem(storageKey)
    } catch {
      storage.removeItem(storageKey)
    }
  }
}

/** Starts watching the session once: a sign-out, another person, team or role empties what no longer fits. */
function listenToSession(): void {
  if (isListeningToSession) return
  isListeningToSession = true
  stopListeningToSession = onStudioSessionChanged(purgeOtherScopes)
}

/**
 * What was cached under `key` for the current person, or null when there is nothing (or the
 * cache is off).
 *
 * @param key - Names the data, including what it depends on, e.g. `runs:{"agentId":"a1"}` (string)
 */
export function readCached<Data>(key: string): Data | null {
  const scope = currentScope()
  if (!scope) return null
  listenToSession()
  const inMemory = memoryEntries.get(key)
  if (inMemory) return inMemory.scope === scope ? (inMemory.value as Data) : null
  const storage = safeStorage()
  if (!storage) return null
  try {
    const raw = storage.getItem(storagePrefix + key)
    if (raw === null) return null
    const stored = JSON.parse(raw) as Partial<CacheEntry> | null
    if (!stored || stored.scope !== scope || !('value' in stored)) {
      storage.removeItem(storagePrefix + key)
      return null
    }
    memoryEntries.set(key, { scope, value: stored.value })
    return stored.value as Data
  } catch {
    return null
  }
}

/**
 * Remembers `value` under `key` for the current person. Does nothing when the cache is off. A
 * value that cannot be stored in the tab (too big) stays in memory only.
 *
 * @param key - Same key {@link readCached} reads (string)
 * @param value - Plain, JSON-safe data (unknown)
 */
export function writeCached(key: string, value: unknown): void {
  const scope = currentScope()
  if (!scope) return
  listenToSession()
  memoryEntries.set(key, { scope, value })
  try {
    safeStorage()?.setItem(storagePrefix + key, JSON.stringify({ scope, value }))
  } catch {
    // Storage full or blocked: the in-memory copy still serves this tab.
  }
}

/** Forgets everything, for every person: on sign-out and when the team changes. */
export function clearDataCache(): void {
  memoryEntries.clear()
  const storage = safeStorage()
  if (!storage) return
  for (const storageKey of storageKeys(storage)) storage.removeItem(storageKey)
}

/** Forgets everything and stops watching the session (tests). */
export function resetDataCacheForTests(): void {
  clearDataCache()
  stopListeningToSession?.()
  stopListeningToSession = null
  isListeningToSession = false
}
