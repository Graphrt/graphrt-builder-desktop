import { lastStudioSession, onStudioSessionChanged } from './webSession'

const productTitle = 'Graphrt Studio'

/**
 * The browser tab title: the product name, with the team in front once the server names it.
 *
 * @example
 * studioTabTitle('insignia') // 'insignia · Graphrt Studio'
 * studioTabTitle(undefined) // 'Graphrt Studio'
 */
export function studioTabTitle(team: string | undefined): string {
  const name = team?.trim()
  return name ? `${name} · ${productTitle}` : productTitle
}

/**
 * Keeps `document.title` in step with the session (Studio only). The team is only known after
 * the session check, so the tab starts as the plain product name.
 *
 * @returns An unsubscribe function
 */
export function keepStudioTabTitle(): () => void {
  const apply = () => {
    document.title = studioTabTitle(lastStudioSession()?.team)
  }
  apply()
  return onStudioSessionChanged(apply)
}
