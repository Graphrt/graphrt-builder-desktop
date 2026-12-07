import { useState, type ReactNode } from 'react'
import { Skeleton } from '@/components/ui'
import type { Run } from '@/api/types'
import { HomeSectionHeader } from './HomeSectionHeader'
import { buildWeekValue, formatSavedTime, minutesPerRunChoices, readMinutesPerRun, saveMinutesPerRun } from './weekValue'
import { useT } from '@/i18n'

interface WeekValueStripProps {
  /** Newest first; null while loading. */
  runs: Run[] | null
  loadError: Error | null
}

function ValueTile({ label, value, note }: { label: string; value: ReactNode; note?: ReactNode }) {
  return (
    <div className="flex min-w-0 flex-col gap-1 rounded-[14px] border border-line bg-surface p-[18px]">
      <span className="truncate text-[13px] text-muted">{label}</span>
      <span className="truncate text-[26px] font-semibold leading-tight tabular-nums">{value}</span>
      {note && <span className="truncate text-[13px] text-ink-2">{note}</span>}
    </div>
  )
}

/**
 * "Last 7 days": four tiles that show the value of the agents in plain numbers: runs done,
 * how often they worked, time saved (an estimate the user can change) and the main result.
 * Nothing shows before the first run of the week, so no tile ever reads as a fake zero.
 */
export function WeekValueStrip({ runs, loadError }: WeekValueStripProps) {
  const t = useT().home
  const [minutesPerRun, setMinutesPerRun] = useState(readMinutesPerRun)
  if (loadError) return null
  const week = runs ? buildWeekValue(runs, minutesPerRun) : null
  if (week && week.succeededCount + week.failedCount === 0) return null
  return (
    <section aria-labelledby="home-week" className="flex flex-col gap-3">
      <HomeSectionHeader headingId="home-week" heading={t.lastSevenDays} />
      {week === null ? (
        <div className="grid grid-cols-2 gap-3 @min-[720px]:grid-cols-4">
          {[0, 1, 2, 3].map((tile) => (
            <Skeleton key={tile} className="h-[92px] rounded-[14px]" />
          ))}
        </div>
      ) : (
        <div className="grid grid-cols-2 gap-3 @min-[720px]:grid-cols-4">
          <ValueTile label={t.weekRunsDone} value={week.succeededCount} note={week.failedCount > 0 ? t.weekFailedNote(week.failedCount) : t.weekNoneFailed} />
          <ValueTile label={t.weekWorked} value={week.successPercent === null ? '-' : `${week.successPercent}%`} />
          <ValueTile
            label={t.weekTimeSaved}
            value={formatSavedTime(week.savedMinutes)}
            note={
              <label className="flex items-center gap-1">
                <span className="truncate">{t.weekMinutesPerRun}</span>
                <select
                  aria-label={t.weekMinutesPerRunLabel}
                  value={minutesPerRun}
                  onChange={(event) => {
                    const minutes = Number(event.target.value)
                    setMinutesPerRun(minutes)
                    saveMinutesPerRun(minutes)
                  }}
                  className="rounded-md border border-line bg-surface px-1 py-0.5 text-[13px] text-ink"
                >
                  {minutesPerRunChoices.map((minutes) => (
                    <option key={minutes} value={minutes}>
                      {t.weekMinutesChoice(minutes)}
                    </option>
                  ))}
                </select>
              </label>
            }
          />
          {week.topResult ? <ValueTile label={week.topResult.label} value={week.topResult.value} /> : <ValueTile label={t.weekMainResult} value="-" note={t.weekNoCounter} />}
        </div>
      )}
    </section>
  )
}
