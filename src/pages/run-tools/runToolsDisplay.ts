import type { RecordedRun } from '@/api/recordingTypes'

/** How a recorded run is named in the picker: its day and time. */
export function describeRecordedRun(run: RecordedRun, locale: string): string {
  const when = new Date(run.startedAt)
  if (Number.isNaN(when.getTime())) return run.startedAt
  return when.toLocaleString(locale, { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' })
}
