import { matchRoutes } from 'react-router-dom'
import { screenPatterns } from '@/routes'

/**
 * "Report a problem" opens the report form of the Graphrt console with technical data after `#`
 * of its address, the part a browser never sends to a server:
 * `https://console.graphrt.com/report#produk=desktop&versi=0.4.13&layar=/runs/problems`.
 * The field names are the form's own. The desktop app builds the address in Rust
 * (`src-tauri/src/crash_reports/problem_report.rs`); Graphrt Studio and the browser preview build
 * it here with the same rules. The window only ever names the screen by its route pattern
 * (`/agents/:agentId/steps`), so agent names, file names, folders, keys, emails, team names and
 * error messages never reach the address.
 */

export const REPORT_FORM_URL = 'https://console.graphrt.com/report'
/** The support address of graphrt (also in the README and on the report form). */
export const SUPPORT_EMAIL = 'hello@graphrt.com'

/** The products the form knows that this code can be. */
export type ReportProduct = 'desktop' | 'studio'

/** The console's names of the fields this app fills in, in the order of the address. */
export type ReportFieldKey = 'produk' | 'versi' | 'sistem' | 'arsitektur' | 'layar' | 'nomor_crash'

export interface ReportField {
  key: ReportFieldKey
  value: string
}

/** What a button knows about where the problem happened. Sent to the backend as is. */
export interface ProblemReportContext {
  /** The route pattern of the screen (see {@link screenPattern}). */
  screen?: string
  /** A local crash report id, from the notice after a crash (desktop only). */
  crashReportId?: string
}

/** `form`: the console's report form; `email`: a mail to {@link SUPPORT_EMAIL}; `github_issue`: a public issue (desktop only). */
export type ReportChannel = 'form' | 'email' | 'github_issue'

/** What "Copy details" copies, and what opens the form (mirrors `ProblemReportDetails` in Rust). */
export interface ProblemReportDetails {
  fields: ReportField[]
  formUrl: string
  supportEmail: string
}

const MAX_SCREEN_CHARS = 120
const MAX_SCREEN_SEGMENT_CHARS = 24

/**
 * The route pattern of a screen of the app, or null when the address is not one of them.
 * Only the path counts: the query (`?runId=…`) never does.
 *
 * @example
 * screenPattern('/agents/invoice-for-pt-maju/test-result') // "/agents/:agentId/test-result"
 * screenPattern('/somewhere/else') // null
 */
export function screenPattern(pathname: string): string | null {
  const path = pathname.split(/[?#]/, 1)[0] || '/'
  if (path === '/') return '/'
  const matches = matchRoutes(
    screenPatterns.map((pattern) => ({ path: pattern })),
    path,
  )
  const pattern = matches?.[matches.length - 1]?.route.path ?? null
  return pattern !== null && isScreenPattern(pattern) ? pattern : null
}

/** The route pattern of the screen open now (the app uses a hash router), or null. */
export function currentScreen(): string | null {
  if (typeof window === 'undefined') return null
  const hashPath = window.location.hash.replace(/^#/, '')
  return screenPattern(hashPath || '/')
}

/** Same rule as `is_screen` in Rust: lowercase words and `:parameters`, at most 120 characters. */
export function isScreenPattern(value: string): boolean {
  if (!value.startsWith('/') || value.length > MAX_SCREEN_CHARS) return false
  const rest = value.slice(1)
  if (rest === '') return true
  return rest.split('/').every((segment) => {
    if (segment.length === 0 || segment.length > MAX_SCREEN_SEGMENT_CHARS) return false
    if (segment.startsWith(':')) return /^:[A-Za-z]+$/.test(segment)
    return /^[a-z0-9][a-z0-9-]*$/.test(segment)
  })
}

/** RFC 3986 percent-encoding, like `percent_encode` in Rust: everything but unreserved characters. */
export function percentEncode(text: string): string {
  return Array.from(new TextEncoder().encode(text), (byte) => {
    const character = String.fromCharCode(byte)
    return /[A-Za-z0-9\-._~]/.test(character) ? character : `%${byte.toString(16).toUpperCase().padStart(2, '0')}`
  }).join('')
}

/** `https://console.graphrt.com/report#produk=…&…`. */
export function reportFormUrl(fields: readonly ReportField[]): string {
  return `${REPORT_FORM_URL}#${fields.map((field) => `${field.key}=${percentEncode(field.value)}`).join('&')}`
}

/** The fields Graphrt Studio sends: the product and the screen; Studio has no app version, system or crash reports of its own. */
export function studioReportFields(context: ProblemReportContext): ReportField[] {
  const fields: ReportField[] = [{ key: 'produk', value: 'studio' }]
  if (context.screen && isScreenPattern(context.screen)) fields.push({ key: 'layar', value: context.screen })
  return fields
}

/** Only links to the report form or a mail to support are opened from the web side too. */
export function isReportLink(url: string): boolean {
  return url.startsWith(`${REPORT_FORM_URL}#`) || url.startsWith(`mailto:${SUPPORT_EMAIL}?`)
}

export interface ReportTexts {
  fieldNames: Record<ReportFieldKey, string>
  products: Record<ReportProduct, string>
}

/** "Product: Graphrt Desktop", "App version: 0.4.13", … in the person's language. */
export function reportLines(fields: readonly ReportField[], texts: ReportTexts): string[] {
  return fields.map((field) => {
    const value = field.key === 'produk' && (field.value === 'desktop' || field.value === 'studio') ? texts.products[field.value] : field.value
    return `${texts.fieldNames[field.key]}: ${value}`
  })
}

/** `mailto:hello@graphrt.com?subject=…&body=…`, the same message the desktop app's Rust side writes. */
export function reportEmailUrl(fields: readonly ReportField[], texts: ReportTexts & { mailSubject: string; mailBody: string }): string {
  const body = `${texts.mailBody}\n\n\n${reportLines(fields, texts).join('\n')}`
  return `mailto:${SUPPORT_EMAIL}?subject=${percentEncode(texts.mailSubject)}&body=${percentEncode(body)}`
}
