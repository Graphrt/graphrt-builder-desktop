import type { NotificationTarget } from '@/api/notificationTypes'
import { agentPath, connectionsTabPath, knowledgeDetailPath, routePaths } from '@/routes'
import { settingsSectionKeys } from '@/lib/settings'

/** The Settings section a notification asks for, `?section=updates`. */
export const settingsSectionParam = 'section'

/**
 * The screen a notification opens when it is clicked, or null when it only informs.
 *
 * @param target - What the notification is about (NotificationTarget)
 * @returns A route path, e.g. "/agents/a1/test?runId=r1" (string | null)
 */
export function pathForNotificationTarget(target: NotificationTarget): string | null {
  switch (target.kind) {
    case 'run':
      return agentPath('testRun', target.agentId, { runId: target.runId })
    case 'agent':
      return agentPath('builder', target.agentId)
    case 'knowledge':
      return knowledgeDetailPath(target.knowledgeBaseId)
    case 'inbox':
      return routePaths.inbox
    case 'deploy':
      return agentPath('putOnline', target.agentId)
    case 'plugins':
      return routePaths.plugins
    case 'models':
      return connectionsTabPath('models')
    case 'settings': {
      const isKnownSection = (settingsSectionKeys as readonly string[]).includes(target.section)
      return isKnownSection ? `${routePaths.settings}?${settingsSectionParam}=${target.section}` : routePaths.settings
    }
    case 'none':
      return null
  }
}

const targetKinds: readonly string[] = ['run', 'agent', 'knowledge', 'inbox', 'deploy', 'plugins', 'settings', 'models', 'none']

/** Whether `value` has the shape of a target (what a push or a URL hands over is not trusted). */
export function isNotificationTarget(value: unknown): value is NotificationTarget {
  if (typeof value !== 'object' || value === null) return false
  const kind = (value as { kind?: unknown }).kind
  return typeof kind === 'string' && targetKinds.includes(kind)
}
