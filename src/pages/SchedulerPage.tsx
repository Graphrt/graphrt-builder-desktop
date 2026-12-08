import { useEffect, useState } from 'react'
import { Link } from 'react-router-dom'
import { hasRealBackend } from '@/api/client'
import { getPreviewContent } from '@/api/previewContent'
import { listScheduledRuns } from '@/api/scheduleRules'
import type { Trigger } from '@/api/types'
import { AppShell, PageFrame } from '@/components/layout'
import { StrokeIcon } from '@/components/ui'
import { buildCalendarEntries, formatWeekRange, getWeekDates, type PastRun, type ScheduleTrigger } from '@/lib/scheduleCalendar'
import { useAgentNames } from '@/hooks/useAgentNames'
import { useLoadedData } from '@/hooks/useRunData'
import { useTriggers } from '@/hooks/useTriggers'
import { formatZonedIsoDate, getZonedMinuteOfDay } from '@/lib/schedule'
import { routePaths } from '@/routes'
import { RunErrorNotice } from '@/pages/agent-run/RunErrorNotice'
import { CalendarGrid } from './scheduler/CalendarGrid'
import { ScheduleEmptyState } from './scheduler/ScheduleEmptyState'
import { ScheduleList } from './scheduler/ScheduleList'
import { ScheduleRulesPanel } from './scheduler/ScheduleRulesPanel'
import { ScheduleToolbar, type ScheduleViewMode } from './scheduler/ScheduleToolbar'
import { TriggersPanel } from './scheduler/TriggersPanel'
import { getRunHistoryWindow, sortTriggersByOrder, toPastRuns, toScheduleTrigger } from './scheduler/schedulerViewModel'
import { messages } from '@/i18n'

/** Dark promo card pointing to moving schedules onto a server so they run with the computer off. */
function RemoteRunnerPromo() {
  return (
    <Link to={routePaths.settings} className="flex items-center gap-3 rounded-[14px] bg-ink px-4 py-3.5 no-underline !text-inverse hover:bg-ink-2">
      <StrokeIcon size={20} className="shrink-0 text-inverse-accent">
        <path d="M7 18a4 4 0 0 1-.6-8 6 6 0 0 1 11.6 1.5A3.5 3.5 0 0 1 17.5 18z" />
      </StrokeIcon>
      <span className="flex flex-col gap-0.5">
        <span className="font-semibold">{messages().schedule.runsEvenWhenTheComputerIs}</span>
        <span className="text-[13px] text-line-strong">{messages().schedule.moveSchedulesToYourOwnServer}</span>
      </span>
    </Link>
  )
}

/** The calendar's zone: the first schedule's, else this computer's (the preview is pinned to the design's). */
function resolveTimezone(triggers: Trigger[]): string {
  if (triggers[0]) return triggers[0].timezone
  const previewTimeZone = getPreviewContent()?.scheduler.timeZone
  if (previewTimeZone) return previewTimeZone
  return Intl.DateTimeFormat().resolvedOptions().timeZone || 'UTC'
}

/**
 * Backend triggers as calendar triggers, plus (in the browser preview) the mockup's event and
 * webhook triggers, which the backend cannot hold yet and which toggle locally.
 */
function useSchedulerTriggers(now: Date) {
  const getAgentName = useAgentNames()
  const { triggers, error, toggleError, setEnabled } = useTriggers()
  const schedulerPreview = getPreviewContent()?.scheduler ?? null
  const [mockTriggers, setMockTriggers] = useState(() => schedulerPreview?.eventTriggers ?? [])

  const backendTriggers = triggers.map((trigger) => {
    const agentName = getAgentName(trigger.agentId)
    return toScheduleTrigger(trigger, agentName, schedulerPreview?.shortNamesByAgentId.get(trigger.agentId), now)
  })
  const allTriggers = [...backendTriggers, ...mockTriggers]
  const scheduleTriggers: ScheduleTrigger[] = schedulerPreview ? sortTriggersByOrder(allTriggers, schedulerPreview.triggerOrderById) : allTriggers

  const toggleTrigger = (triggerId: string) => {
    const backendTrigger = triggers.find((trigger) => trigger.id === triggerId)
    if (backendTrigger) {
      void setEnabled(triggerId, !backendTrigger.enabled)
      return
    }
    setMockTriggers((current) => current.map((trigger) => (trigger.id === triggerId ? { ...trigger, isEnabled: !trigger.isEnabled } : trigger)))
  }

  return { triggers, scheduleTriggers, timezone: resolveTimezone(triggers), error: error ?? toggleError, toggleTrigger }
}

/** The current instant, refreshed every minute so the "now" line and "next run" labels stay right. */
function useNow(): Date {
  const [now, setNow] = useState(() => new Date())
  useEffect(() => {
    const timer = window.setInterval(() => setNow(new Date()), 60_000)
    return () => window.clearInterval(timer)
  }, [])
  return now
}

/** Runs the schedules started on `weekDates`, placed on their trigger rows. */
function usePastRuns(weekDates: string[], triggers: Trigger[], timezone: string): { pastRuns: PastRun[]; error: Error | null } {
  const { since, until } = getRunHistoryWindow(weekDates)
  const { data: runs, error } = useLoadedData(() => listScheduledRuns(since, until), [since, until])
  const pastRuns = toPastRuns(runs ?? [], triggers, timezone).filter((pastRun) => weekDates.includes(pastRun.date))
  return { pastRuns, error }
}

/**
 * Screen 10 · Scheduler.
 * A week calendar of every scheduled run with the trigger list and global schedule rules alongside.
 * Triggers come from `listTriggers` and their switches call `setTriggerEnabled`; planned runs are
 * drawn from each trigger's cron expression and past runs from `listScheduledRuns`. The browser
 * preview is pinned to the design's week.
 */
export function SchedulerPage() {
  const [viewMode, setViewMode] = useState<ScheduleViewMode>('week')
  const [weekOffset, setWeekOffset] = useState(0)
  const [selectedTriggerId, setSelectedTriggerId] = useState<string | null>(null)
  const now = useNow()
  const { triggers, scheduleTriggers, timezone, error, toggleTrigger } = useSchedulerTriggers(now)

  const todayIsoDate = getPreviewContent()?.scheduler.todayIsoDate ?? formatZonedIsoDate(new Date(), timezone)
  const weekDates = getWeekDates(todayIsoDate, weekOffset)
  const { pastRuns, error: historyError } = usePastRuns(weekDates, triggers, timezone)
  const visibleDates = viewMode === 'day' ? [weekDates.includes(todayIsoDate) ? todayIsoDate : weekDates[0]] : weekDates
  const nowMinuteOfDay = getZonedMinuteOfDay(now, timezone)
  const entries = buildCalendarEntries({ dates: visibleDates, triggers: scheduleTriggers, todayIsoDate, nowMinuteOfDay, runs: pastRuns })
  const hasClockTriggers = scheduleTriggers.length > 0
  const selectTrigger = (triggerId: string) => setSelectedTriggerId((current) => (current === triggerId ? null : triggerId))
  const viewLabel = viewMode === 'day' ? messages().schedule.dayView : viewMode === 'week' ? messages().schedule.weekView : messages().schedule.listView

  return (
    <AppShell activeNav="schedule" agents={{ kind: 'list' }}>
      <PageFrame layout="wrap">
        <ScheduleToolbar
          subtitle={`${formatWeekRange(weekDates)} · ${timezone}`}
          viewMode={viewMode}
          onViewModeChange={setViewMode}
          onShiftWeek={(direction) => setWeekOffset((currentOffset) => currentOffset + direction)}
        />
        {error && (
          <div className="flex-[1_1_100%]">
            <RunErrorNotice title={messages().schedule.couldNotUpdateTheSchedules} error={error} />
          </div>
        )}
        {historyError && (
          <div className="flex-[1_1_100%]">
            <RunErrorNotice title={messages().schedule.couldNotLoadPastRuns} error={historyError} />
          </div>
        )}
        {!hasClockTriggers ? (
          <section aria-label={viewLabel} className="min-w-0 flex-[999_1_620px] rounded-2xl border border-line bg-surface">
            <ScheduleEmptyState kind="noTriggers" />
          </section>
        ) : viewMode === 'list' ? (
          <ScheduleList entries={entries} todayIsoDate={todayIsoDate} label={viewLabel} selectedTriggerId={selectedTriggerId} onSelectTrigger={selectTrigger} />
        ) : (
          <div className="flex min-w-0 flex-[999_1_620px] flex-col gap-3">
            {entries.length === 0 && (
              <div className="overflow-hidden rounded-2xl border border-line bg-surface">
                <ScheduleEmptyState kind="noRuns" scope={viewMode === 'day' ? 'day' : 'week'} compact />
              </div>
            )}
            <CalendarGrid
              dates={visibleDates}
              entries={entries}
              todayIsoDate={todayIsoDate}
              nowMinuteOfDay={nowMinuteOfDay}
              label={viewLabel}
              selectedTriggerId={selectedTriggerId}
              onSelectTrigger={selectTrigger}
            />
          </div>
        )}
        <aside aria-label={messages().schedule.triggersAndRules} className="flex min-w-0 flex-[1_1_340px] flex-col gap-4">
          <TriggersPanel triggers={scheduleTriggers} selectedTriggerId={selectedTriggerId} onSelectTrigger={selectTrigger} onToggleTrigger={toggleTrigger} />
          <ScheduleRulesPanel />
          {/* Running schedules on a server does not exist yet, so the desktop app does not advertise it. */}
          {!hasRealBackend() && <RemoteRunnerPromo />}
        </aside>
      </PageFrame>
    </AppShell>
  )
}
