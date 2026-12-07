/**
 * What the team did, and the comments on its runs. Studio only: the server answers the commands
 * `list_team_activity`, `list_comments`, `add_comment` and `delete_comment` (contract in
 * docs/business-view.md). Mirrors that contract; keep both in sync.
 */

/** A person of the team, as the server names them. */
export interface TeamActor {
  id: string
  name: string
}

export type TeamActivityKind = 'run_started' | 'run_succeeded' | 'run_failed' | 'approval_answered' | 'agent_shared' | 'agent_edited' | 'comment_added' | 'member_joined'

export const teamActivityKinds: readonly TeamActivityKind[] = ['run_started', 'run_succeeded', 'run_failed', 'approval_answered', 'agent_shared', 'agent_edited', 'comment_added', 'member_joined']

export interface TeamActivityEvent {
  id: string
  /** RFC 3339. */
  at: string
  kind: TeamActivityKind
  /** Who did it; null for a schedule or the system. */
  actor: TeamActor | null
  agentId: string | null
  agentName: string | null
  runId: string | null
}

/** What a comment is about. */
export interface CommentTarget {
  kind: 'run' | 'agent'
  id: string
}

export interface TeamComment {
  id: string
  target: CommentTarget
  author: TeamActor
  text: string
  /** RFC 3339. */
  createdAt: string
  /** The signed-in person wrote it, so they can delete it. */
  isMine: boolean
}

/** `supported` is false when the server does not know the commands yet: show nothing, not an error. */
export interface TeamActivityResult {
  supported: boolean
  events: TeamActivityEvent[]
}

export interface CommentsResult {
  supported: boolean
  comments: TeamComment[]
}

export const maxCommentLength = 2000
