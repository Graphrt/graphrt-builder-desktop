/**
 * The notification center. Mirrors the serde types in `src-tauri/src/notifications`.
 * One row of the bell is an {@link AppNotification}; Settings > Notifications edits one
 * {@link KindPreference} per {@link NotificationKind}.
 */

/** What happened; one kind is one row of Settings > Notifications. */
export type NotificationKind =
  | 'run_finished'
  | 'run_failed'
  | 'approval_needed'
  | 'chat_handoff'
  | 'daily_summary'
  | 'change'
  | 'credit'
  | 'app_update'
  | 'deploy'
  | 'plugin'
  | 'problem'

/** Every kind, in the order Settings lists them (the backend sends them in this order too). */
export const notificationKinds: readonly NotificationKind[] = [
  'approval_needed',
  'run_failed',
  'run_finished',
  'chat_handoff',
  'change',
  'credit',
  'deploy',
  'plugin',
  'app_update',
  'daily_summary',
  'problem',
]

export type NotificationSeverity = 'info' | 'success' | 'warning' | 'error'

/** What a click on a notification opens (see `src/lib/notificationTarget.ts`). */
export type NotificationTarget =
  | { kind: 'run'; agentId: string; runId: string }
  | { kind: 'agent'; agentId: string }
  | { kind: 'knowledge'; knowledgeBaseId: string }
  | { kind: 'inbox' }
  | { kind: 'deploy'; agentId: string }
  | { kind: 'plugins' }
  | { kind: 'settings'; section: string }
  | { kind: 'models' }
  | { kind: 'none' }

export interface AppNotification {
  id: string
  kind: NotificationKind
  severity: NotificationSeverity
  title: string
  body: string
  target: NotificationTarget
  /** RFC 3339 time it was made, or last repeated. */
  createdAt: string
  isRead: boolean
}

/** Payload of the `notification` event: the unread number, and what just came (or null after reading). */
export interface NotificationEventPayload {
  unreadCount: number
  added: AppNotification | null
}

/** Where one kind of notification goes. */
export interface KindPreference {
  kind: NotificationKind
  /** Listed in the bell. */
  inbox: boolean
  /** Shown outside the app: a system notification on the desktop, a browser push in Studio. */
  system: boolean
}

export interface NotificationPreferences {
  kinds: KindPreference[]
}
