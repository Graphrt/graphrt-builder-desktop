import type { TeamActivityEvent } from '@/api/teamActivityTypes'
import { formatRelativeTime } from './homeLinks'
import { messages } from '@/i18n'

/**
 * One plain sentence for a team event: "Dewi ran Weekly sales report". A run nobody started
 * (a schedule) says "A schedule", a person the server did not name "Someone".
 */
export function describeTeamEvent(event: TeamActivityEvent): string {
  const t = messages().home
  const who = event.actor?.name ?? (event.kind === 'run_started' || event.kind === 'run_succeeded' || event.kind === 'run_failed' ? t.teamEventSchedule : t.teamEventSomeone)
  if (event.kind === 'member_joined') return t.teamEvent.member_joined(who)
  return t.teamEvent[event.kind](who, event.agentName ?? t.teamEventAnAgent)
}

/** "12 min ago" for the event's time. */
export function describeTeamEventTime(event: TeamActivityEvent, now: Date = new Date()): string {
  return formatRelativeTime(event.at, now)
}
