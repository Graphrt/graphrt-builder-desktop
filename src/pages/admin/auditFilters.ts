import { auditOutcomes, type AuditOutcome, type AuditQuery } from '@/api/adminAudit'

/** The filters of the activity log as the form holds them: text and dates as typed. */
export interface AuditFilterForm {
  /** `YYYY-MM-DD` from a date input, or empty. */
  since: string
  until: string
  actor: string
  /** An action group such as `secret.`, or empty for anything. */
  action: string
  outcome: '' | AuditOutcome
}

export const emptyAuditFilterForm: AuditFilterForm = { since: '', until: '', actor: '', action: '', outcome: '' }

/** The groups the action filter offers: the prefixes of the events the team server writes. */
export const auditActionGroups = ['workspace.', 'member.', 'invite.', 'secret.', 'project.', 'version.', 'registry.', 'service.', 'auth.'] as const

/** Reads an `AuditOutcome` out of a select's value. */
export function toAuditOutcome(value: string): '' | AuditOutcome {
  return auditOutcomes.find((outcome) => outcome === value) ?? ''
}

/** Midnight at the start of a `YYYY-MM-DD` day in this browser's time zone, or null when it is not a date. */
function startOfDay(day: string): Date | null {
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(day)
  if (!match) return null
  const [, year, month, date] = match
  const instant = new Date(Number(year), Number(month) - 1, Number(date))
  return Number.isNaN(instant.getTime()) ? null : instant
}

/**
 * Turns the form into a query. "Until" is the end of that day, so picking the same day twice
 * shows that whole day.
 *
 * @param form - What the person typed (AuditFilterForm)
 * @returns The query without paging (AuditQuery)
 */
export function toAuditQuery(form: AuditFilterForm): AuditQuery {
  const since = startOfDay(form.since)
  const untilDay = startOfDay(form.until)
  const until = untilDay ? new Date(untilDay.getFullYear(), untilDay.getMonth(), untilDay.getDate() + 1) : null
  const actor = form.actor.trim()
  return {
    ...(since ? { since } : {}),
    ...(until ? { until } : {}),
    ...(actor ? { actor } : {}),
    ...(form.action ? { action: form.action } : {}),
    ...(form.outcome ? { outcome: form.outcome } : {}),
  }
}

/** True when both days are set and the start is after the end. */
export function isDateRangeBackwards(form: AuditFilterForm): boolean {
  const since = startOfDay(form.since)
  const until = startOfDay(form.until)
  return since !== null && until !== null && since.getTime() > until.getTime()
}
