import { BackendError, callBackend, hasRealBackend } from './client'
import { sampleTeamActivityBackend } from './sampleBackend/teamActivity'
import { teamActivityKinds, type CommentTarget, type CommentsResult, type TeamActivityEvent, type TeamActivityKind, type TeamActivityResult, type TeamActor, type TeamComment } from './teamActivityTypes'

/** Team activity and comments (Studio). One place that knows the shape of the server's answers. */

/** How many events Home asks for. */
export const homeActivityLimit = 8

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null
}

function readText(value: unknown): string | null {
  return typeof value === 'string' && value.length > 0 ? value : null
}

function readActor(value: unknown): TeamActor | null {
  if (!isRecord(value)) return null
  const id = readText(value.id)
  const name = readText(value.name)
  return id && name ? { id, name } : null
}

function isKind(value: unknown): value is TeamActivityKind {
  return teamActivityKinds.includes(value as TeamActivityKind)
}

/** Reads the events of `list_team_activity`; entries without an id, a time or a known kind are dropped. */
export function parseTeamActivity(body: unknown): TeamActivityEvent[] {
  const list = isRecord(body) && Array.isArray(body.events) ? body.events : []
  return list.flatMap((entry): TeamActivityEvent[] => {
    if (!isRecord(entry)) return []
    const id = readText(entry.id)
    const at = readText(entry.at)
    if (!id || !at || !isKind(entry.kind)) return []
    return [{ id, at, kind: entry.kind, actor: readActor(entry.actor), agentId: readText(entry.agentId), agentName: readText(entry.agentName), runId: readText(entry.runId) }]
  })
}

/** Reads the comments of `list_comments`; entries without an id, an author or a text are dropped. */
export function parseComments(body: unknown, target: CommentTarget): TeamComment[] {
  const list = isRecord(body) && Array.isArray(body.comments) ? body.comments : []
  return list.flatMap((entry): TeamComment[] => {
    if (!isRecord(entry)) return []
    const id = readText(entry.id)
    const author = readActor(entry.author)
    const text = readText(entry.text)
    const createdAt = readText(entry.createdAt)
    if (!id || !author || !text || !createdAt) return []
    return [{ id, target, author, text, createdAt, isMine: entry.isMine === true }]
  })
}

/** The server does not know the command (an older Studio): not an error, there is just nothing to show. */
export function isUnsupportedByServer(error: unknown): boolean {
  if (!(error instanceof BackendError)) return false
  const code: string = error.code
  return code === 'not_found' || code === 'unsupported' || code === 'unknown_command' || /unexpected command|HTTP 404|HTTP 501/i.test(error.message)
}

/** The latest events of the team, newest first. */
export async function listTeamActivity(limit: number = homeActivityLimit): Promise<TeamActivityResult> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleTeamActivityBackend.listTeamActivity(limit)
  try {
    return { supported: true, events: parseTeamActivity(await callBackend('list_team_activity', { limit })) }
  } catch (error) {
    if (isUnsupportedByServer(error)) return { supported: false, events: [] }
    throw error
  }
}

/** Comments on a run or an agent, oldest first. */
export async function listComments(target: CommentTarget): Promise<CommentsResult> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleTeamActivityBackend.listComments(target)
  try {
    return { supported: true, comments: parseComments(await callBackend('list_comments', { target }), target) }
  } catch (error) {
    if (isUnsupportedByServer(error)) return { supported: false, comments: [] }
    throw error
  }
}

/** Adds a comment as the signed-in person (operators and owners; the server refuses viewers). */
export async function addComment(target: CommentTarget, text: string): Promise<void> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleTeamActivityBackend.addComment(target, text)
  await callBackend('add_comment', { target, text })
}

/** Deletes a comment: its author, or an owner. */
export async function deleteComment(commentId: string): Promise<void> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleTeamActivityBackend.deleteComment(commentId)
  await callBackend('delete_comment', { commentId })
}
