import { dateLocaleTag } from '@/i18n/format'

const minuteMs = 60_000
const hourMs = 60 * minuteMs
const dayMs = 24 * hourMs

/**
 * How long ago something was, in the current language: "5 minutes ago", "3 hours ago", "yesterday",
 * and a date from a week on.
 *
 * @param isoTime - RFC 3339 time (string)
 * @param now - The current time in ms, so a test can fix it (number)
 * @returns The text, or an empty string for a time that does not parse (string)
 */
export function formatTimeAgo(isoTime: string, now: number = Date.now()): string {
  const time = Date.parse(isoTime)
  if (Number.isNaN(time)) return ''
  const elapsed = Math.max(0, now - time)
  const formatter = new Intl.RelativeTimeFormat(dateLocaleTag(), { numeric: 'auto' })
  if (elapsed < minuteMs) return formatter.format(0, 'second')
  if (elapsed < hourMs) return formatter.format(-Math.floor(elapsed / minuteMs), 'minute')
  if (elapsed < dayMs) return formatter.format(-Math.floor(elapsed / hourMs), 'hour')
  if (elapsed < 7 * dayMs) return formatter.format(-Math.floor(elapsed / dayMs), 'day')
  return new Date(time).toLocaleDateString(dateLocaleTag(), { day: 'numeric', month: 'short' })
}
