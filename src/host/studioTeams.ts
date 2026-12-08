/**
 * The teams of the signed-in person in Graphrt Studio, for the team switcher (`GET /__cell/teams`).
 * Each team has its own address, so switching is going there. The list only holds teams the person
 * owns or belongs to: the server answers for the person who is signed in and nobody else.
 */

/** One team of the person. */
export interface StudioTeam {
  slug: string
  name: string
  /** Where the team lives (a full address). */
  url: string
  /** Whether the person owns the team (else they are a member). */
  owner: boolean
  /** Whether this is the team the page is on. */
  current: boolean
}

/** The answer of `GET /__cell/teams`. */
export interface StudioTeams {
  teams: StudioTeam[]
  /** The signup page, where "Create a new team" goes; null when this Studio has no signup. */
  createUrl: string | null
  /** Whether the person has made as many teams as one account may (signup then lists their teams). */
  atLimit: boolean
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null
}

/** Whether `text` is an http(s) address (a team's link is never anything else). */
function isWebAddress(text: unknown): text is string {
  if (typeof text !== 'string') return false
  try {
    const url = new URL(text)
    return url.protocol === 'https:' || url.protocol === 'http:'
  } catch {
    return false
  }
}

/**
 * Reads an answer of `GET /__cell/teams`, keeping only well-formed teams and web addresses.
 *
 * @example
 * parseStudioTeams({ teams: [], createUrl: null, atLimit: false }).teams // []
 */
export function parseStudioTeams(body: unknown): StudioTeams {
  if (!isRecord(body) || !Array.isArray(body.teams)) throw new Error('The server answered the team list with something unexpected')
  const teams: StudioTeam[] = []
  for (const entry of body.teams) {
    if (!isRecord(entry) || typeof entry.slug !== 'string' || !isWebAddress(entry.url)) continue
    teams.push({
      slug: entry.slug,
      name: typeof entry.name === 'string' && entry.name.length > 0 ? entry.name : entry.slug,
      url: entry.url,
      owner: entry.owner === true,
      current: entry.current === true,
    })
  }
  return { teams, createUrl: isWebAddress(body.createUrl) ? body.createUrl : null, atLimit: body.atLimit === true }
}

/**
 * Asks which teams the signed-in person owns or belongs to.
 *
 * @returns The teams, or null when this server has no team list (a single Studio, not a cell)
 * @throws Error - when the server cannot be reached or refuses
 */
export async function fetchStudioTeams(): Promise<StudioTeams | null> {
  const response = await fetch('/__cell/teams', { credentials: 'same-origin', headers: { Accept: 'application/json' } })
  if (response.status === 404) return null
  if (!response.ok) throw new Error(`The server could not list your teams (HTTP ${response.status})`)
  return parseStudioTeams(await response.json())
}
