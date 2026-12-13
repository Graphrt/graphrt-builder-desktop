/**
 * The sites a recording may act on, checked here with the same rules as the backend
 * (`src-tauri/src/browser_recorder/domains.rs`) so the form can say what is wrong before anything
 * opens. The backend checks again.
 */

const MAX_SITES = 10

/** The site of a web address (`https://Tugas.example.com/x` gives `tugas.example.com`), or `null`. */
export function siteOfAddress(address: string): string | null {
  try {
    const parsed = new URL(address.trim())
    if (parsed.protocol !== 'https:' && parsed.protocol !== 'http:') return null
    return parsed.hostname.toLowerCase() || null
  } catch {
    return null
  }
}

function isSiteName(entry: string): boolean {
  const name = entry.startsWith('*.') ? entry.slice(2) : entry
  const labels = name.split('.')
  return (
    labels.length >= 2 &&
    entry.length <= 253 &&
    labels.every((label) => label.length > 0 && label.length <= 63 && /^[a-z0-9]([a-z0-9-]*[a-z0-9])?$/.test(label))
  )
}

function covers(entry: string, site: string): boolean {
  if (!entry.startsWith('*.')) return entry === site
  const suffix = entry.slice(2)
  return site.length > suffix.length && site.endsWith(`.${suffix}`)
}

/** What was typed in the list (one site per line, commas also separate): lower case, no repeats. */
export function parseSites(text: string): string[] {
  const sites: string[] = []
  for (const entry of text.split(/[\n,]+/)) {
    const site = entry.trim().toLowerCase()
    if (site && !sites.includes(site)) sites.push(site)
  }
  return sites
}

export type SitesProblem = 'not_a_site' | 'too_many' | 'missing_start_site'

/**
 * What is wrong with the list for a recording that starts on `address`, or `null`.
 * An empty list is fine: it stands for the address's own site.
 */
export function sitesProblem(address: string, sites: string[]): SitesProblem | null {
  if (sites.length > MAX_SITES) return 'too_many'
  if (!sites.every(isSiteName)) return 'not_a_site'
  const start = siteOfAddress(address)
  if (start && sites.length > 0 && !sites.some((entry) => covers(entry, start))) return 'missing_start_site'
  return null
}

/** Whether `name` is a valid saved-login name: 1 to 40 lower-case letters, digits or `-`. */
export function isProfileName(name: string): boolean {
  return /^[a-z0-9-]{1,40}$/.test(name)
}
