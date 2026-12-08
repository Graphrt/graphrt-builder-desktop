import {
  buildCalendarEntries,
  calendarHourHeight,
  getCalendarHourLabels,
  getInitialScrollMinute,
  layoutDayEntries,
  type CalendarEntry,
  type ScheduleTrigger,
} from '@/lib/scheduleCalendar'

const everyDay = [0, 1, 2, 3, 4, 5, 6]

function buildTrigger(overrides: Partial<ScheduleTrigger> & { hour?: number; minute?: number } = {}): ScheduleTrigger {
  const { hour = 0, minute = 0, ...rest } = overrides
  return { id: 'scraper', agentName: 'Daily Business Scraper', shortName: 'Daily Business Scraper', description: 'Every day at 00:00', iconKind: 'schedule', isEnabled: true, recurrence: { hour, minute, weekdays: everyDay }, ...rest }
}

function buildEntry(hour: number, minute: number, key = `${hour}:${minute}`): CalendarEntry {
  return { key, date: '2026-12-08', hour, minute, triggerId: key, title: key, detail: '', kind: 'planned' }
}

describe('getCalendarHourLabels', () => {
  it('covers the whole day', () => {
    const labels = getCalendarHourLabels()
    expect(labels).toHaveLength(24)
    expect(labels[0]).toEqual({ hour: 0, label: '00:00' })
    expect(labels[23]).toEqual({ hour: 23, label: '23:00' })
  })
})

describe('buildCalendarEntries', () => {
  const dates = ['2026-12-07', '2026-12-08', '2026-12-09']

  it('keeps a 00:00 run, which the old 06:00 to 12:00 window dropped', () => {
    const entries = buildCalendarEntries({ dates, triggers: [buildTrigger({ hour: 0 })], todayIsoDate: '2026-12-08', nowMinuteOfDay: 12 * 60 })
    expect(entries.find((entry) => entry.date === '2026-12-09')).toMatchObject({ hour: 0, minute: 0, kind: 'planned', detail: '00:00' })
  })

  it('shows an off trigger as paused on every day, never silently dropping it', () => {
    const entries = buildCalendarEntries({ dates, triggers: [buildTrigger({ isEnabled: false })], todayIsoDate: '2026-12-08', nowMinuteOfDay: 12 * 60 })
    expect(entries.map((entry) => entry.kind)).toEqual(['paused', 'paused', 'paused'])
    expect(entries[0].detail).toBe('00:00 · Off')
  })

  it('plans a run later today but not one that already passed without a recorded run', () => {
    const later = buildCalendarEntries({ dates: ['2026-12-08'], triggers: [buildTrigger({ hour: 18 })], todayIsoDate: '2026-12-08', nowMinuteOfDay: 12 * 60 + 23 })
    const earlier = buildCalendarEntries({ dates: ['2026-12-08'], triggers: [buildTrigger({ hour: 7 })], todayIsoDate: '2026-12-08', nowMinuteOfDay: 12 * 60 + 23 })
    expect(later).toHaveLength(1)
    expect(later[0].kind).toBe('planned')
    expect(earlier).toHaveLength(0)
  })

  it('prefers a recorded run over the plan', () => {
    const entries = buildCalendarEntries({
      dates: ['2026-12-08'],
      triggers: [buildTrigger({ hour: 7 })],
      todayIsoDate: '2026-12-08',
      nowMinuteOfDay: 12 * 60,
      runs: [{ triggerId: 'scraper', runId: 'run-1', date: '2026-12-08', outcome: 'done', summary: '14 sent' }],
    })
    expect(entries).toMatchObject([{ kind: 'done', detail: '14 sent', runId: 'run-1' }])
  })
})

describe('layoutDayEntries', () => {
  it('puts a block at its hour and minute', () => {
    const [layout] = layoutDayEntries([buildEntry(9, 30)])
    expect(layout.top).toBe(9.5 * calendarHourHeight)
    expect(layout).toMatchObject({ column: 0, columnCount: 1 })
  })

  it('places runs at the same time side by side', () => {
    const layouts = layoutDayEntries([buildEntry(9, 0, 'a'), buildEntry(9, 0, 'b'), buildEntry(9, 0, 'c')])
    expect(layouts.map((layout) => layout.column)).toEqual([0, 1, 2])
    expect(layouts.every((layout) => layout.columnCount === 3)).toBe(true)
  })

  it('stacks runs an hour apart in one full-width column', () => {
    const layouts = layoutDayEntries([buildEntry(9, 0, 'a'), buildEntry(10, 0, 'b')])
    expect(layouts.map((layout) => [layout.column, layout.columnCount])).toEqual([[0, 1], [0, 1]])
  })

  it('splits only the group that overlaps', () => {
    const layouts = layoutDayEntries([buildEntry(9, 0, 'a'), buildEntry(9, 15, 'b'), buildEntry(14, 0, 'c')])
    expect(layouts.map((layout) => layout.columnCount)).toEqual([2, 2, 1])
  })
})

describe('getInitialScrollMinute', () => {
  it('goes to the run nearest the current time, so a 00:00 run is not hidden', () => {
    expect(getInitialScrollMinute([buildEntry(0, 0)], 12 * 60 + 23)).toBe(0)
  })

  it('keeps the current time in view when a run is close to it', () => {
    expect(getInitialScrollMinute([buildEntry(13, 0)], 12 * 60 + 23)).toBe(12 * 60 + 23)
  })

  it('starts at the earliest run of the stretch around the nearest one', () => {
    expect(getInitialScrollMinute([buildEntry(7, 0), buildEntry(9, 0), buildEntry(10, 0)], 12 * 60 + 23)).toBe(7 * 60)
  })

  it('falls back to the current time, or the morning when today is out of view and nothing is planned', () => {
    expect(getInitialScrollMinute([], 15 * 60)).toBe(15 * 60)
    expect(getInitialScrollMinute([], null)).toBe(8 * 60)
  })

  it('goes to the earliest-looking run when today is out of view', () => {
    expect(getInitialScrollMinute([buildEntry(19, 0), buildEntry(9, 0)], null)).toBe(9 * 60)
  })
})
