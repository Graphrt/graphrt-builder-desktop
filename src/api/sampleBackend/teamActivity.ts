import { BackendError } from '../client'
import type { CommentTarget, CommentsResult, TeamActivityResult, TeamComment, TeamActivityEvent } from '../teamActivityTypes'
import { respondWith } from './sampleResponse'

/** Sample team activity and comments for the browser preview and tests. */

const dewi = { id: 'u-dewi', name: 'Dewi Lestari' }
const raka = { id: 'u-raka', name: 'Raka Pratama' }

function minutesAgo(minutes: number): string {
  return new Date(Date.now() - minutes * 60_000).toISOString()
}

function buildEvents(): TeamActivityEvent[] {
  return [
    { id: 'e1', at: minutesAgo(12), kind: 'approval_answered', actor: raka, agentId: 'catering-assistant', agentName: 'Catering assistant', runId: 'r1' },
    { id: 'e2', at: minutesAgo(95), kind: 'run_started', actor: dewi, agentId: 'maps-leads', agentName: 'Maps leads to WhatsApp', runId: 'r2' },
    { id: 'e3', at: minutesAgo(97), kind: 'run_succeeded', actor: null, agentId: 'morning-digest', agentName: 'Morning email digest', runId: 'r3' },
    { id: 'e4', at: minutesAgo(300), kind: 'agent_edited', actor: dewi, agentId: 'maps-leads', agentName: 'Maps leads to WhatsApp', runId: null },
    { id: 'e5', at: minutesAgo(1500), kind: 'comment_added', actor: raka, agentId: 'maps-leads', agentName: 'Maps leads to WhatsApp', runId: 'r2' },
  ]
}

let comments: TeamComment[] = []
let nextCommentNumber = 1

/** Starts the sample over (tests). */
export function resetSampleTeamActivity(): void {
  comments = [{ id: 'c0', target: { kind: 'run', id: 'sample-run' }, author: raka, text: 'Prices look right to me, go ahead.', createdAt: minutesAgo(40), isMine: false }]
  nextCommentNumber = 1
}
resetSampleTeamActivity()

function sameTarget(first: CommentTarget, second: CommentTarget): boolean {
  return first.kind === second.kind && first.id === second.id
}

export const sampleTeamActivityBackend = {
  listTeamActivity: (limit: number): Promise<TeamActivityResult> => respondWith(() => ({ supported: true, events: buildEvents().slice(0, limit) })),
  listComments: (target: CommentTarget): Promise<CommentsResult> =>
    respondWith(() => ({ supported: true, comments: comments.filter((comment) => sameTarget(comment.target, target)).map((comment) => ({ ...comment })) })),
  addComment: (target: CommentTarget, text: string): Promise<void> =>
    respondWith(() => {
      if (text.trim().length === 0) throw new BackendError('invalid_input', 'a comment cannot be empty')
      comments = [...comments, { id: `c${nextCommentNumber++}`, target, author: dewi, text: text.trim(), createdAt: new Date().toISOString(), isMine: true }]
    }),
  deleteComment: (commentId: string): Promise<void> =>
    respondWith(() => {
      const comment = comments.find((entry) => entry.id === commentId)
      if (!comment) throw new BackendError('not_found', `comment ${commentId} not found`)
      if (!comment.isMine) throw new BackendError('invalid_input', 'only the author or an owner can delete a comment')
      comments = comments.filter((entry) => entry.id !== commentId)
    }),
}
