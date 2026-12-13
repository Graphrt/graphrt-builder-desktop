/**
 * Record a browser task (New agent). Keep in sync with `src-tauri/src/browser_recorder`.
 * Typed values appear only as the plugin describes them (length and first characters), and
 * never for a password, one-time code or card number: the plugin does not read those fields.
 */

/** Where the recording is. `idle`: no recording. */
/**
 * Whether a test run can be watched (a visible window, each step framed) with the installed plugin:
 * `needs_update` when the plugin is older than `0.1.0-experimental.4`.
 */
export type WatchSupport = 'ready' | 'needs_update' | 'unavailable'

export type RecorderPhase = 'logging_in' | 'recording' | 'paused' | 'ended' | 'idle'

export interface BeginRecordingRequest {
  name: string
  url: string
  /** The sites the recording may act on, as the person confirmed them (empty: the address's own site). */
  domains: string[]
  /** A saved login to start with, or to make first. */
  profile: string | null
  /** Make the saved login `profile` first: a window opens for the person to log in. */
  logInFirst: boolean
}

export interface LiveStep {
  n: number
  op: string
  /** The plugin's own description (English). */
  description: string
  /** Marked as sensitive: its value is dropped when the recording stops. */
  sensitive: boolean
}

export interface LiveInput {
  name: string
  label: string
  sensitive: boolean
}

export interface RecorderView {
  phase: RecorderPhase
  steps: LiveStep[]
  inputs: LiveInput[]
  warnings: string[]
  elapsedSeconds: number
  /** Why the recording ended by itself (window closed, a limit), when it did. */
  stopReason: string | null
  domains: string[]
}

/** How "I'm logged in" went. */
export type LoginCheck = 'window_open' | 'not_saved' | 'recording'

export type ReviewOp = 'click' | 'type' | 'press' | 'select' | 'wait_for'

export interface ReviewStep {
  /** Node id in the workflow (`s3`). */
  id: string
  n: number
  op: ReviewOp | string
  /** How the element is named on the page, when the recording knows. */
  target: string | null
  /** The key pressed or the option chosen. */
  detail: string | null
  /** Only a CSS path finds the element: it breaks when the page is rebuilt. */
  fragile: boolean
  /** The start input a typed value was turned into. */
  input: string | null
}

export interface ReviewInput {
  name: string
  label: string
  /** Asked for at every run, never kept. */
  secret: boolean
  /** What was typed while recording (never for a secret). */
  default: string | null
}

export interface Draft {
  /** Send back with the edits to save. */
  yaml: string
  review: { steps: ReviewStep[]; inputs: ReviewInput[]; hosts: string[] }
  warnings: string[]
  stopReason: string | null
  name: string
  domains: string[]
  profile: string | null
}

export interface SaveRecordingRequest {
  yaml: string
  name: string
  removeSteps: string[]
  secretInputs: string[]
  /** Sites to add to the plugin's list of sites it may act on, so the saved agent can run. */
  allowDomains: string[]
}
