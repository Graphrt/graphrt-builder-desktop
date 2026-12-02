import { sampleHost } from './sample'
import { tauriHost } from './tauri'
import type { Host, HostCapability, HostKind } from './types'
import { webHost } from './web'

export type * from './types'
export { sampleHost } from './sample'
export { tauriHost } from './tauri'
export { webHost } from './web'

/** True inside the Tauri window; false in a plain browser or jsdom. */
export function isTauriWindow(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window
}

export interface HostEnvironment {
  /** The build includes the sample backend (`__SAMPLE_BACKEND__`: dev server and tests). */
  sampleBackendBuilt: boolean
  /** The build is Graphrt Studio (`vite --mode web`, `__WEB_HOST__`). */
  webBuild: boolean
  /** The page runs inside the Tauri window. */
  insideTauriWindow: boolean
}

/**
 * Which host the app runs on. Inside the Tauri window it is always `tauri`. Outside it, the
 * Studio build talks to its server (`web`); a build with the sample backend is the browser
 * preview (`sample`); the production desktop build has no sample backend, so it stays `tauri`
 * like the desktop app it is.
 */
export function selectHostKind(environment: HostEnvironment): HostKind {
  if (environment.insideTauriWindow) return 'tauri'
  if (environment.webBuild) return 'web'
  return environment.sampleBackendBuilt ? 'sample' : 'tauri'
}

const hostsByKind: Record<HostKind, Host> = { tauri: tauriHost, web: webHost, sample: sampleHost }

/** Test override of the host kind ({@link setHostKindForTests}). */
let hostKindOverride: HostKind | null = null

/** The host for the current window. Checked on every call, so tests can switch it. */
export function getHost(): Host {
  if (hostKindOverride) return hostsByKind[hostKindOverride]
  return hostsByKind[selectHostKind({ sampleBackendBuilt: __SAMPLE_BACKEND__, webBuild: __WEB_HOST__, insideTauriWindow: isTauriWindow() })]
}

/** Runs the app on another host in tests (null goes back to the detected one). */
export function setHostKindForTests(kind: HostKind | null): void {
  hostKindOverride = kind
}

/**
 * True when the backend is a real one (the desktop app or the Studio server), false in the
 * browser preview and tests, where `src/api/*` answers from the sample backend.
 */
export function hasRealBackend(): boolean {
  return getHost().kind !== 'sample'
}

/**
 * Whether the current host can do something beyond calling the backend.
 *
 * @example
 * hostCan('phoneAccess') // true in the desktop app, false in Graphrt Studio
 */
export function hostCan(capability: HostCapability): boolean {
  return getHost().capabilities[capability]
}
