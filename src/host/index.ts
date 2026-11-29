import { sampleHost } from './sample'
import { tauriHost } from './tauri'
import type { Host, HostKind } from './types'

export type * from './types'
export { sampleHost } from './sample'
export { tauriHost } from './tauri'

/** True inside the Tauri window; false in a plain browser or jsdom. */
export function isTauriWindow(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window
}

export interface HostEnvironment {
  /** The build includes the sample backend (`__SAMPLE_BACKEND__`: dev server and tests). */
  sampleBackendBuilt: boolean
  /** The page runs inside the Tauri window. */
  insideTauriWindow: boolean
}

/**
 * Which host the app runs on. Inside the Tauri window it is always `tauri`. Outside it, a build
 * with the sample backend is the browser preview (`sample`); the production build has no
 * sample backend, so it stays `tauri` like the desktop app it is.
 */
export function selectHostKind(environment: HostEnvironment): HostKind {
  return environment.sampleBackendBuilt && !environment.insideTauriWindow ? 'sample' : 'tauri'
}

const hostsByKind: Record<HostKind, Host> = { tauri: tauriHost, sample: sampleHost }

/** The host for the current window. Checked on every call, so tests can switch it. */
export function getHost(): Host {
  return hostsByKind[selectHostKind({ sampleBackendBuilt: __SAMPLE_BACKEND__, insideTauriWindow: isTauriWindow() })]
}
