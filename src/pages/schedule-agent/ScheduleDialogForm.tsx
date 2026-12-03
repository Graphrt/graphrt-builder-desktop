import { useState, type FormEvent } from 'react'
import { Link } from 'react-router-dom'
import { createTrigger, setTriggerEnabled, updateTrigger } from '@/api/triggers'
import type { FlowInput, NewTrigger, Trigger } from '@/api/types'
import { Icon, joinClassNames, popupBorderClassNames } from '@/components/ui'
import { InputControl } from '@/pages/agent-run/RunInputsForm'
import { initialRunInputValues, parseRunInputValues, type RunInputValues } from '@/pages/agent-run/runInputValues'
import { defaultScheduleSettings, scheduleTimeZoneOptions, type AgentScheduleSettings } from '@/pages/schedule-agent/scheduleOptions'
import { FrequencyRadioTiles, ScheduleFieldset, StackedField, WeekdayToggleGroup, scheduleControlClassNames } from '@/pages/schedule-agent/ScheduleFormFields'
import { PluginTriggerField, type PluginTriggerChoice } from '@/pages/schedule-agent/PluginTriggerField'
import { useSchedulePreview } from '@/hooks/useTriggers'
import { buildCronExpression, formatFireTime, formatTimeOfDay, parseCronExpression } from '@/lib/schedule'
import { toError } from '@/lib/errors'
import { routePaths } from '@/routes'
import { messages } from '@/i18n'

/** The dialog promises "A missed run starts when it wakes up": the run-once policy. */
const dialogMissedRunPolicy = 'run_once'

/** Cron expression for the form's "When" choice, or null for "By hand" or an incomplete choice. */
function buildSettingsCron(settings: AgentScheduleSettings): string | null {
  return buildCronExpression({ frequency: settings.frequency, time: settings.time, customWeekdays: settings.customWeekdays })
}

/**
 * The trigger to create for the form, or null when nothing should be scheduled.
 *
 * @param agentId - The agent being scheduled (string)
 * @param settings - The "When" choice (AgentScheduleSettings)
 * @param inputs - The agent's own run inputs; an agent without inputs gets an empty object (Record<string, unknown>)
 */
export function buildNewTrigger(agentId: string, settings: AgentScheduleSettings, inputs: Record<string, unknown>): NewTrigger | null {
  const cronExpression = buildSettingsCron(settings)
  if (!cronExpression) return null
  return { agentId, cronExpression, timezone: settings.timeZone, missedRunPolicy: dialogMissedRunPolicy, inputs }
}

/**
 * The schedule an agent already has, as dialog settings: the first trigger whose cron the dialog can
 * show. Null when there is none, so the dialog opens with its defaults.
 */
export function scheduledTrigger(triggers: Trigger[]): Trigger | null {
  return triggers.find((trigger) => parseCronExpression(trigger.cronExpression) !== null) ?? null
}

/** Dialog settings for a stored trigger; the defaults when it is null. */
export function settingsFromTrigger(trigger: Trigger | null): AgentScheduleSettings {
  const recurrence = trigger ? parseCronExpression(trigger.cronExpression) : null
  if (!trigger || !recurrence) return defaultScheduleSettings
  const cron = trigger.cronExpression
  const probe = (frequency: AgentScheduleSettings['frequency']) =>
    buildCronExpression({ frequency, time: formatTimeOfDay(recurrence.hour, recurrence.minute), customWeekdays: recurrence.weekdays }) === cron
  const frequency = probe('daily') ? 'daily' : probe('weekdays') ? 'weekdays' : 'custom'
  return {
    frequency: trigger.enabled ? frequency : 'manual',
    time: formatTimeOfDay(recurrence.hour, recurrence.minute),
    customWeekdays: recurrence.weekdays,
    timeZone: trigger.timezone,
  }
}

function RunnerAwakeNotice() {
  return (
    <div className="flex items-start gap-3 rounded-xl bg-canvas px-4 py-3.5">
      <Icon name="monitor" size={18} className="mt-px shrink-0 text-ink-2" />
      <span className="flex flex-col gap-1 leading-normal">
        <span>{messages().schedule.runsWhileThisComputerIsAwake}</span>
        <Link to={routePaths.settings} className="font-medium">
          {messages().schedule.wantItAlwaysOnRunIt}
        </Link>
      </span>
    </div>
  )
}

/** "Next runs: Thu 19 Nov 09:00 · Fri 20 Nov 09:00 …" under the time fields. */
function NextRunsPreview({ settings }: { settings: AgentScheduleSettings }) {
  const cronExpression = buildSettingsCron(settings)
  const { fireTimes, error } = useSchedulePreview(cronExpression, settings.timeZone)
  if (settings.frequency === 'manual') return <span className="text-[13px] text-body">{messages().schedule.runsOnlyWhenYouStartIt}</span>
  if (!cronExpression) return <span className="text-[13px] text-body">{messages().schedule.pickATimeAndAtLeast}</span>
  if (error) return <span className="text-[13px] text-danger">{messages().schedule.couldNotPreviewThisSchedule}{' '}{error.message}</span>
  if (fireTimes.length === 0) return null
  return (
    <span aria-live="polite" className="text-[13px] text-body">
      {messages().schedule.nextRuns}{' '}{fireTimes.map((fireTime) => formatFireTime(fireTime, settings.timeZone)).join(' · ')}
    </span>
  )
}

/** The dialog's frame: title, the agent's name, a close button, and the page's children below. */
export function ScheduleDialogFrame({ agentName, onClose, onSubmit, children }: { agentName: string; onClose: () => void; onSubmit?: (event: FormEvent<HTMLFormElement>) => void; children: React.ReactNode }) {
  return (
    <form
      role="dialog"
      aria-modal="true"
      aria-label={messages().schedule.runItOnASchedule}
      onSubmit={onSubmit}
      className={joinClassNames('box-border flex w-full max-w-[620px] flex-col gap-6 rounded-[20px] bg-surface p-8 shadow-[0_24px_64px_rgba(0,0,0,0.18)]', popupBorderClassNames)}
    >
      <div className="flex items-start justify-between gap-3">
        <div className="flex flex-col gap-1">
          <h2 className="m-0 text-[24px] font-semibold">{messages().schedule.runItOnASchedule}</h2>
          <span className="text-body">{agentName}</span>
        </div>
        <button
          type="button"
          aria-label={messages().schedule.close}
          onClick={onClose}
          className="flex size-9 cursor-pointer items-center justify-center rounded-lg border-0 bg-canvas text-ink-2 hover:bg-selected"
        >
          <Icon name="close" size={16} />
        </button>
      </div>
      {children}
    </form>
  )
}

interface ScheduleDialogFormProps {
  agentId: string
  agentName: string
  /** The agent's own start inputs; none means nothing is asked or saved for each run. */
  inputs: FlowInput[]
  /** The agent's stored triggers; the first readable one fills the form and is updated on save. */
  triggers: Trigger[]
  pluginTrigger: PluginTriggerChoice
  onClose: () => void
  onActivated: (settings: AgentScheduleSettings, triggerId: string | null) => void
}

/** The schedule form of one agent: "When", an optional plugin event, and the agent's own inputs. */
export function ScheduleDialogForm({ agentId, agentName, inputs, triggers, pluginTrigger, onClose, onActivated }: ScheduleDialogFormProps) {
  const storedTrigger = scheduledTrigger(triggers)
  const [scheduleSettings, setScheduleSettings] = useState<AgentScheduleSettings>(() => settingsFromTrigger(storedTrigger))
  const [inputValues, setInputValues] = useState<RunInputValues>(() => initialRunInputValues(inputs, storedTrigger?.inputs ?? null))
  const [isSaving, setIsSaving] = useState(false)
  const [saveError, setSaveError] = useState<Error | null>(null)
  const isManualOnly = scheduleSettings.frequency === 'manual'
  const parsedInputs = parseRunInputValues(inputs, inputValues)
  const timeZoneOptions = scheduleTimeZoneOptions.some((option) => option.value === scheduleSettings.timeZone)
    ? scheduleTimeZoneOptions
    : [...scheduleTimeZoneOptions, { value: scheduleSettings.timeZone, label: scheduleSettings.timeZone }]

  const updateSetting = <Key extends keyof AgentScheduleSettings>(key: Key, value: AgentScheduleSettings[Key]) =>
    setScheduleSettings((previousSettings) => ({ ...previousSettings, [key]: value }))

  const saveSchedule = async (): Promise<string | null> => {
    const newTrigger = buildNewTrigger(agentId, scheduleSettings, parsedInputs.inputs)
    if (!newTrigger) {
      if (storedTrigger?.enabled) await setTriggerEnabled(storedTrigger.id, false)
      return null
    }
    const saved = storedTrigger ? await updateTrigger(storedTrigger.id, newTrigger) : await createTrigger(newTrigger)
    if (!saved.enabled) await setTriggerEnabled(saved.id, true)
    return saved.id
  }

  const activateAgent = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    if (!buildSettingsCron(scheduleSettings) && !isManualOnly) {
      setSaveError(new Error(messages().schedule.pickATimeAndAtLeast))
      return
    }
    if (!isManualOnly && parsedInputs.problems.length > 0) {
      setSaveError(new Error(parsedInputs.problems.join(' · ')))
      return
    }
    setIsSaving(true)
    setSaveError(null)
    try {
      const triggerId = await saveSchedule()
      await pluginTrigger.save()
      onActivated(scheduleSettings, triggerId)
    } catch (saveFailure) {
      setSaveError(toError(saveFailure))
      setIsSaving(false)
    }
  }

  return (
    <ScheduleDialogFrame agentName={agentName} onClose={onClose} onSubmit={(event) => void activateAgent(event)}>
      <ScheduleFieldset legend={messages().schedule.when}>
        <FrequencyRadioTiles value={scheduleSettings.frequency} onChange={(frequency) => updateSetting('frequency', frequency)} />
        {scheduleSettings.frequency === 'custom' && (
          <WeekdayToggleGroup value={scheduleSettings.customWeekdays} onChange={(weekdays) => updateSetting('customWeekdays', weekdays)} />
        )}
        <div className="grid grid-cols-2 gap-2.5">
          <StackedField label={messages().schedule.time}>
            <input
              type="time"
              value={scheduleSettings.time}
              disabled={isManualOnly}
              onChange={(event) => updateSetting('time', event.target.value)}
              className={`${scheduleControlClassNames} disabled:opacity-50`}
            />
          </StackedField>
          <StackedField label={messages().schedule.timeZone}>
            <select
              value={scheduleSettings.timeZone}
              disabled={isManualOnly}
              onChange={(event) => updateSetting('timeZone', event.target.value)}
              className={`${scheduleControlClassNames} px-2.5 disabled:opacity-50`}
            >
              {timeZoneOptions.map((timeZone) => (
                <option key={timeZone.value} value={timeZone.value}>
                  {timeZone.label}
                </option>
              ))}
            </select>
          </StackedField>
        </div>
        <NextRunsPreview settings={scheduleSettings} />
        <PluginTriggerField choice={pluginTrigger} inputs={inputs} />
      </ScheduleFieldset>

      {inputs.length > 0 && !isManualOnly && (
        <ScheduleFieldset legend={messages().schedule.eachRun}>
          {inputs.map((input) => (
            <InputControl
              key={input.name}
              input={input}
              value={inputValues[input.name] ?? ''}
              onChange={(value) => setInputValues((current) => ({ ...current, [input.name]: value }))}
            />
          ))}
        </ScheduleFieldset>
      )}

      <RunnerAwakeNotice />

      {saveError && (
        <div role="alert" className="rounded-xl border border-danger-soft px-4 py-3 text-[13px] text-danger">
          {messages().schedule.couldNotActivateTheSchedule}{' '}{saveError.message}
        </div>
      )}

      <div className="flex justify-end gap-2">
        <button
          type="button"
          onClick={onClose}
          className="h-11 cursor-pointer rounded-xl border border-line-strong bg-surface px-[18px] text-[14px] font-medium text-ink hover:bg-subtle"
        >
          {messages().schedule.cancel}
        </button>
        <button
          type="submit"
          disabled={isSaving}
          className="h-11 cursor-pointer rounded-xl border-0 bg-ink px-5 text-[14px] font-semibold text-inverse hover:bg-ink-2 disabled:cursor-not-allowed disabled:opacity-50"
        >
          {isSaving ? messages().schedule.activating : messages().schedule.activateAgent}
        </button>
      </div>
    </ScheduleDialogFrame>
  )
}
