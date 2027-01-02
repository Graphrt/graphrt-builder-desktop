import { getLocale, messages } from '@/i18n'
import { localizedRecord } from '@/i18n/localized'
import { explainClosedModel, explainErrorKind, type ClosedModelFailure, type ErrorHelp } from '@/lib/errorHelp'
/**
 * Turns graphrt / HTTP client error text into a plain sentence for the run screens. The raw text
 * stays available (shown under "Technical details").
 */

export interface HumanizedRunError {
  /** Plain sentence, e.g. "Could not reach api.example.com: that address doesn't exist". */
  summary: string
  /** The error as graphrt reported it. */
  raw: string
  /** 0-based iteration item the error came from ("iteration item 0 failed: …"), if any. */
  itemIndex: number | null
  /** The explanation of the error kind (what to do next), when the kind is known. */
  help: ErrorHelp | null
}

const itemPrefixPattern = /iteration item (\d+) failed:\s*/i
const loopPrefixPattern = /loop round (\d+) failed:\s*/i
/** graphrt error-type prefixes such as "connection: " or "http: ". */
const typePrefixPattern = /^(?:[a-z_]+:\s+)+/i
const urlHostPattern = /https?:\/\/([^/\s:?#'"]+)/i
const bareHostPattern = /\b((?:[a-z0-9-]+\.)+[a-z]{2,})\b/i

const statusSentences: Readonly<Record<number, string>> = localizedRecord(() => messages().agentRun.httpStatus)

/**
 * Finds the host an error is about: from the error's own URL, else from the step's detail
 * ("POST api.example.com").
 */
export function extractErrorHost(rawError: string, stepDetail: string | null = null): string | null {
  const fromError = urlHostPattern.exec(rawError)?.[1]
  if (fromError) return fromError
  if (!stepDetail) return null
  return urlHostPattern.exec(stepDetail)?.[1] ?? bareHostPattern.exec(stepDetail)?.[1] ?? null
}

function readStatusCode(text: string): number | null {
  const match = /(?:status(?: code)?|http|returned|responded with)\D{0,12}([1-5]\d\d)\b/i.exec(text)
  return match ? Number(match[1]) : null
}

function describeStatus(statusCode: number, host: string | null): string | null {
  if (statusSentences[statusCode]) return statusSentences[statusCode]
  if (statusCode >= 500) return messages().agentRun.serverProblem(host ?? messages().agentRun.theService, statusCode)
  return null
}

function describeKnownProblem(message: string, host: string | null): string | null {
  const target = host ?? messages().agentRun.theServer
  if (/dns error|failed to lookup address|nodename nor servname|name or service not known|getaddrinfo|ENOTFOUND|no such host/i.test(message)) {
    return messages().agentRun.cannotReach(target)
  }
  const t = messages().agentRun
  if (/connection refused|ECONNREFUSED/i.test(message)) return t.refusedConnection(host ?? t.theServerCapital)
  if (/timed out|timeout|deadline exceeded/i.test(message)) return t.tookTooLong(host ?? t.theService)
  if (/certificate|tls|ssl/i.test(message)) return t.noSecureConnection(target)
  if (/connection reset|broken pipe|network is unreachable|error sending request/i.test(message)) return t.couldNotConnect(target)
  const statusCode = readStatusCode(message)
  return statusCode === null ? null : describeStatus(statusCode, host)
}

/** graphrt's labels in front of a provider's answer: the round or item of a loop or iteration, then "bad request". */
const badRequestLabelPattern = /^((?:(?:iteration item|loop round) \d+ failed:\s*)*)bad request:\s*/i
/** The kind graphrt puts in front of a run's own error ("model_bad_request: bad request: …"). */
const badRequestKindPattern = /^model_bad_request:\s*/

/**
 * A refused model call in the provider's words: without graphrt's kind and its "bad request" label, which is wrong
 * for an unknown model (OpenAI answers 404). Other errors are returned as they are.
 *
 * @example
 * withoutBadRequestLabel('model_bad_request: bad request: The model `gpt-4o-mni` does not exist') // 'The model `gpt-4o-mni` does not exist'
 */
export function withoutBadRequestLabel(text: string): string {
  if (!badRequestKindPattern.test(text) && !badRequestLabelPattern.test(text)) return text
  return text.replace(badRequestKindPattern, '').replace(badRequestLabelPattern, '$1').trim()
}

/**
 * The text for the "Original message" box under an explained run error: the words of whoever answered, not the
 * app's own sentence (which the box's headline already says in the person's language).
 *
 * - A model its vendor shut down: only what the provider answered (`closedModel.providerMessage`), nothing when it
 *   said nothing. A run stored before the app kept those words apart has them after "<vendor> said: ".
 * - A model that refused the request (`model_bad_request`): the provider's answer without graphrt's "bad request"
 *   label, which is wrong for an unknown model (404) and says nothing the answer does not.
 * - Anything else: the error as it is.
 *
 * @example
 * originalMessage('bad request: The model `gpt-4o-mni` does not exist', 'model_bad_request', null)
 * // 'The model `gpt-4o-mni` does not exist'
 */
export function originalMessage(rawError: string, errorType: string | null, closedModel: ClosedModelFailure | null): string {
  if (closedModel) {
    if (closedModel.providerMessage !== undefined) return closedModel.providerMessage
    const said = /\b said: /.exec(rawError)
    return said ? rawError.slice(said.index + said[0].length).replace(badRequestLabelPattern, '$1').trim() : ''
  }
  if (errorType === 'model_bad_request') return withoutBadRequestLabel(rawError)
  return rawError
}

function capitalize(text: string): string {
  return text.charAt(0).toUpperCase() + text.slice(1)
}

/**
 * Explains a run error in plain words.
 *
 * @param rawError - The error text from `node_failed` / `run_failed` (string)
 * @param stepDetail - The failing step's flow-summary detail, used to name the host (string | null)
 * @param errorType - The event's `error_type` (the plugin's or graphrt's error kind), if known (string | null)
 * @param closedModel - The event's `closed_model`: the step's model was shut down by its vendor (ClosedModelFailure | null)
 * @returns The sentence, the raw text, the iteration item it came from and the kind's explanation (HumanizedRunError)
 *
 * @example
 * humanizeRunError('connection: iteration item 0 failed: error sending request: dns error: failed to lookup address information', 'POST promo.example.com')
 * // { summary: "Could not reach promo.example.com: that address doesn't exist", itemIndex: 0, raw: … }
 */
export function humanizeRunError(rawError: string, stepDetail: string | null = null, errorType: string | null = null, closedModel: ClosedModelFailure | null = null): HumanizedRunError {
  const itemMatch = itemPrefixPattern.exec(rawError) ?? loopPrefixPattern.exec(rawError)
  const itemIndex = itemMatch ? Number(itemMatch[1]) : null
  const message = rawError.replace(itemPrefixPattern, '').replace(loopPrefixPattern, '').replace(typePrefixPattern, '').trim()
  const host = extractErrorHost(rawError, stepDetail)
  const help = closedModel ? explainClosedModel(closedModel) : explainErrorKind(errorType, rawError)
  // Which model was shut down, since when and what to switch to, in the app's language.
  if (closedModel && help) return { summary: help.headline, raw: rawError, itemIndex, help }
  // A known network or HTTP problem names the host, so it beats the kind's general sentence.
  // The raw text is English (graphrt and plugins write it), so outside English it is not the headline:
  // a plain sentence in the app's language says it, and the raw text stays in `raw` for the details.
  const unexplained = getLocale() === 'en' ? capitalize(message || messages().agentRun.somethingWentWrong) : messages().agentRun.somethingWentWrong
  const summary = describeKnownProblem(rawError, host) ?? help?.headline ?? unexplained
  return { summary, raw: rawError, itemIndex, help }
}
