import { callBackend, hasRealBackend } from './client'
import { getHost } from '@/host'
import { messages } from '@/i18n'
import { sampleKnowledgeConnectorBackend } from './sampleBackend/knowledgeConnectors'
import type {
  ConnectorSignInResult,
  ConnectorWebSignInProgress,
  ConnectorWebSignInStart,
  ConnectorSignInSetup,
  KnowledgeSource,
  NewConnectorSource,
  OAuthProvider,
  SyncSchedule,
} from './knowledgeTypes'

/**
 * Knowledge sources that sync from a web site, an API, Google Drive, Notion or
 * SharePoint (screen 18). Adding one starts its first sync in the background;
 * progress arrives as `knowledge-event`s like any other source.
 */

export function addConnectorSource(knowledgeBaseId: string, source: NewConnectorSource): Promise<KnowledgeSource> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleKnowledgeConnectorBackend.addConnectorSource(knowledgeBaseId, source)
  return callBackend('add_knowledge_connector_source', { knowledgeBaseId, source })
}

export function setSourceSchedule(sourceId: string, schedule: SyncSchedule): Promise<KnowledgeSource> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleKnowledgeConnectorBackend.setSourceSchedule(sourceId, schedule)
  return callBackend('set_knowledge_source_schedule', { sourceId, schedule })
}

/** "Sync now" on one source. */
export function syncKnowledgeSource(sourceId: string): Promise<KnowledgeSource> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleKnowledgeConnectorBackend.syncKnowledgeSource(sourceId)
  return callBackend('sync_knowledge_source', { sourceId })
}

export function connectorSignInSetup(provider: OAuthProvider): Promise<ConnectorSignInSetup> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleKnowledgeConnectorBackend.connectorSignInSetup(provider)
  return callBackend('knowledge_connector_sign_in_setup', { provider })
}

/**
 * Opens the browser to sign in (read only access); resolves when the sign-in is done. In Studio the sign-in is
 * a window of this browser that returns to the team's own address, and the page waits for the server to say it
 * is done. Call it straight from the click: browsers only open a window during a click.
 */
export function signInConnector(provider: OAuthProvider, client?: { clientId?: string; clientSecret?: string }): Promise<ConnectorSignInResult> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleKnowledgeConnectorBackend.signInConnector(provider)
  if (getHost().kind === 'web') return signInInWindow(provider, client)
  return callBackend('sign_in_knowledge_connector', { provider, client: client ?? null })
}

/** How long the page waits for the person to finish in the window. */
const webSignInMinutes = 10
/** One wait at the server, in seconds (the server keeps it shorter than any proxy's timeout). */
const webSignInSliceSeconds = 25
/** After the person closes the window, how long the page still waits for an answer already on its way. */
const closedWindowGraceSeconds = 3

async function signInInWindow(provider: OAuthProvider, client?: { clientId?: string; clientSecret?: string }): Promise<ConnectorSignInResult> {
  // Opened first, while the click still counts; it goes to the sign-in address once the server has made it.
  const popup = window.open('', '_blank', 'popup=yes,width=520,height=720')
  if (!popup) throw { code: 'invalid_input', message: messages().knowledgeConnectors.signInWindowBlocked }
  try {
    const start = await callBackend<ConnectorWebSignInStart>('start_knowledge_connector_web_sign_in', { provider, client: client ?? null })
    popup.location.href = start.authorizationUrl
    const deadline = Date.now() + webSignInMinutes * 60_000
    while (Date.now() < deadline) {
      const sliceSeconds = popup.closed ? closedWindowGraceSeconds : webSignInSliceSeconds
      const progress = await callBackend<ConnectorWebSignInProgress>('wait_knowledge_connector_web_sign_in', { state: start.state, sliceSeconds })
      if (progress.status === 'done') return { signInId: progress.signInId, accountLabel: progress.accountLabel }
      if (progress.status === 'failed') throw { code: 'invalid_input', message: progress.message }
      if (popup.closed) throw { code: 'invalid_input', message: messages().knowledgeConnectors.signInTookTooLong }
    }
    throw { code: 'invalid_input', message: messages().knowledgeConnectors.signInTookTooLong }
  } finally {
    if (!popup.closed) popup.close()
  }
}

/** The time zone of this computer as a fixed offset (`+07:00`), for daily schedules. */
export function localUtcOffset(now = new Date()): string {
  const minutes = -now.getTimezoneOffset()
  const sign = minutes >= 0 ? '+' : '-'
  const absolute = Math.abs(minutes)
  return `${sign}${String(Math.floor(absolute / 60)).padStart(2, '0')}:${String(absolute % 60).padStart(2, '0')}`
}

/** A Google Drive folder or file id from a link (`.../folders/<id>`, `?id=<id>`) or the id itself. */
export function driveIdFromLink(text: string): string | null {
  const trimmed = text.trim()
  if (!trimmed) return null
  const fromPath = trimmed.match(/\/(?:folders|d)\/([A-Za-z0-9_-]{10,})/)
  if (fromPath) return fromPath[1]
  const fromQuery = trimmed.match(/[?&]id=([A-Za-z0-9_-]{10,})/)
  if (fromQuery) return fromQuery[1]
  return /^[A-Za-z0-9_-]{10,}$/.test(trimmed) || trimmed === 'root' ? trimmed : null
}
