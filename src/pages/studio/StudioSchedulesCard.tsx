import { useId, useState } from 'react'
import type { OnlineSchedule } from '@/api/deployTypes'
import type { FlowInput } from '@/api/types'
import { Button, Select } from '@/components/ui'
import { useT } from '@/i18n'
import { describeCronSchedule } from '@/lib/schedule'
import { InputControl } from '@/pages/agent-run/RunInputsForm'
import { initialRunInputValues, type RunInputValues } from '@/pages/agent-run/runInputValues'
import { FrequencyRadioTiles, StackedField, WeekdayToggleGroup, scheduleControlClassNames } from '@/pages/schedule-agent/ScheduleFormFields'
import { scheduleTimeZoneOptions } from '@/pages/schedule-agent/scheduleOptions'
import { defaultScheduleDraft, maxOnlineSchedules, scheduleDraftProblem, scheduleFromDraft, type ScheduleDraft } from './onlineSchedules'

interface StudioSchedulesCardProps {
  schedules: OnlineSchedule[]
  onChange: (schedules: OnlineSchedule[]) => void
  /** The agent's own inputs: each run of a schedule gets the values the person gives here. */
  inputs: FlowInput[]
  /** This Studio can make schedules (its role for them is set up). */
  available: boolean
}

function timeZoneLabel(timezone: string): string {
  return scheduleTimeZoneOptions.find((option) => option.value === timezone)?.label ?? timezone
}

/** The form of one new time: when, the time zone and the agent's inputs for every run. */
function NewScheduleForm({ schedules, inputs, onAdd, onCancel }: { schedules: OnlineSchedule[]; inputs: FlowInput[]; onAdd: (schedule: OnlineSchedule) => void; onCancel: () => void }) {
  const t = useT().studio.publish
  const schedule = useT().schedule
  const formId = useId()
  const [draft, setDraft] = useState<ScheduleDraft>(defaultScheduleDraft)
  const [values, setValues] = useState<RunInputValues>(() => initialRunInputValues(inputs, null))
  const [problem, setProblem] = useState<string | null>(null)
  const update = <Key extends keyof ScheduleDraft>(key: Key, value: ScheduleDraft[Key]) => setDraft((current) => ({ ...current, [key]: value }))

  function add() {
    const found = scheduleDraftProblem(draft, inputs, values, schedules, { pickATime: schedule.pickATimeAndAtLeast, tooMany: t.scheduleTooMany(maxOnlineSchedules) })
    const next = found === null ? scheduleFromDraft(draft, inputs, values, schedules) : null
    if (found !== null || next === null) {
      setProblem(found ?? schedule.pickATimeAndAtLeast)
      return
    }
    onAdd(next)
  }

  return (
    <div role="group" aria-labelledby={formId} className="flex flex-col gap-3 rounded-[12px] border border-line bg-subtle p-3">
      <span id={formId} className="text-[13px] font-semibold">
        {t.scheduleAddTitle}
      </span>
      <FrequencyRadioTiles withoutManual value={draft.frequency} onChange={(frequency) => update('frequency', frequency === 'manual' ? 'weekdays' : frequency)} />
      {draft.frequency === 'custom' && <WeekdayToggleGroup value={draft.customWeekdays} onChange={(weekdays) => update('customWeekdays', weekdays)} />}
      <div className="grid grid-cols-2 gap-2.5">
        <StackedField label={schedule.time}>
          <input type="time" value={draft.time} onChange={(event) => update('time', event.target.value)} className={scheduleControlClassNames} />
        </StackedField>
        <StackedField label={schedule.timeZone}>
          <Select value={draft.timeZone} onChange={(timeZone) => update('timeZone', timeZone)} options={scheduleTimeZoneOptions} className={`${scheduleControlClassNames} px-2.5`} />
        </StackedField>
      </div>
      {inputs.length > 0 && (
        <div className="flex flex-col gap-2.5">
          <span className="text-[12px] font-medium text-ink-2">{schedule.eachRun}</span>
          {inputs.map((input) => (
            <InputControl key={input.name} input={input} value={values[input.name] ?? ''} onChange={(value) => setValues((current) => ({ ...current, [input.name]: value }))} />
          ))}
        </div>
      )}
      {problem && (
        <p role="alert" className="m-0 text-[13px] text-danger">
          {problem}
        </p>
      )}
      <div className="flex flex-wrap gap-2">
        <Button size="sm" onClick={add}>
          {t.scheduleAdd}
        </Button>
        <Button size="sm" variant="ghost" onClick={onCancel}>
          {t.scheduleCancel}
        </Button>
      </div>
    </div>
  )
}

/**
 * "Runs by itself" on the Publish page: the times the published agent runs with no one clicking.
 * The list is kept in the page's features and goes live when the person publishes.
 */
export function StudioSchedulesCard({ schedules, onChange, inputs, available }: StudioSchedulesCardProps) {
  const t = useT().studio.publish
  const [isAdding, setIsAdding] = useState(false)
  const unavailable = !available && schedules.length === 0
  return (
    <section aria-label={t.scheduleTitle} className="flex flex-col gap-2 rounded-[14px] border border-line bg-surface p-4">
      <h3 className="m-0 text-[14px] font-semibold">{t.scheduleTitle}</h3>
      <span className="text-[13px] leading-normal text-body">{t.scheduleDetail}</span>
      {unavailable ? (
        <p role="status" className="m-0 text-[13px] leading-normal text-muted">
          {t.scheduleNotSetUp}
        </p>
      ) : (
        <>
          {schedules.length === 0 && !isAdding && <span className="text-[13px] text-muted">{t.scheduleNone}</span>}
          {schedules.length > 0 && (
            <ul className="m-0 flex list-none flex-col gap-1.5 p-0">
              {schedules.map((item) => (
                <li key={item.name} className="flex items-center justify-between gap-3 rounded-[10px] bg-subtle px-3 py-2">
                  <span className="flex flex-col">
                    <span className="text-[13px] font-medium">{describeCronSchedule(item.cron)}</span>
                    <span className="text-[12px] text-muted">{timeZoneLabel(item.timezone)}</span>
                  </span>
                  <Button size="sm" variant="ghost" aria-label={t.scheduleRemove(describeCronSchedule(item.cron))} onClick={() => onChange(schedules.filter((other) => other.name !== item.name))}>
                    {t.scheduleRemoveButton}
                  </Button>
                </li>
              ))}
            </ul>
          )}
          {isAdding ? (
            <NewScheduleForm
              schedules={schedules}
              inputs={inputs}
              onCancel={() => setIsAdding(false)}
              onAdd={(next) => {
                onChange([...schedules, next])
                setIsAdding(false)
              }}
            />
          ) : (
            <span>
              <Button size="sm" variant="secondary" disabled={!available || schedules.length >= maxOnlineSchedules} onClick={() => setIsAdding(true)}>
                {t.scheduleAddButton}
              </Button>
            </span>
          )}
          {schedules.length > 0 && <span className="text-[12px] leading-normal text-muted">{t.scheduleStartsOnPublish}</span>}
        </>
      )}
    </section>
  )
}
