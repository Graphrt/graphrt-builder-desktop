import type { ReactNode } from 'react'
import { StrokeIcon, Switch, joinClassNames } from '@/components/ui'
import type { ScheduleTrigger, TriggerIconKind } from '@/lib/scheduleCalendar'
import { messages } from '@/i18n'

const triggerIconPaths: Record<TriggerIconKind, ReactNode> = {
  schedule: (
    <>
      <circle cx="12" cy="12" r="9" />
      <path d="M12 7v5l3 2" />
    </>
  ),
  email: (
    <>
      <path d="M4 7h16v10H4z" />
      <path d="m4 7 8 6 8-6" />
    </>
  ),
  webhook: <path d="M9 7 4 12l5 5M15 7l5 5-5 5" />,
}

function getTriggerIconClassNames(trigger: ScheduleTrigger): string {
  if (!trigger.isEnabled) return 'bg-canvas text-muted'
  return trigger.iconKind === 'schedule' ? 'bg-brand-soft text-brand-strong' : 'bg-canvas text-ink-2'
}

interface TriggerRowProps {
  trigger: ScheduleTrigger
  isSelected: boolean
  onSelect: (triggerId: string) => void
  onToggle: (triggerId: string) => void
}

/** Second line of a card: when it runs next, or why nothing will. */
function getNextRunText(trigger: ScheduleTrigger): string | null {
  if (!trigger.isEnabled) return messages().schedule.pausedNoNextRun
  return trigger.nextRunLabel ? messages().schedule.nextRunLabel(trigger.nextRunLabel) : null
}

function TriggerRow({ trigger, isSelected, onSelect, onToggle }: TriggerRowProps) {
  const nextRunText = getNextRunText(trigger)
  const rawCronTooltip = trigger.cronExpression ? messages().schedule.cronTooltip(trigger.cronExpression) : undefined
  return (
    <div
      className={joinClassNames(
        'flex flex-col gap-2 rounded-xl border p-3 transition-colors',
        isSelected ? 'border-teal bg-teal/[0.06]' : 'border-line hover:border-line-heavy',
      )}
    >
      <div className="flex items-center gap-3">
        <span className={joinClassNames('flex size-8 shrink-0 items-center justify-center rounded-lg', getTriggerIconClassNames(trigger))}>
          <StrokeIcon size={16}>{triggerIconPaths[trigger.iconKind]}</StrokeIcon>
        </span>
        <button
          type="button"
          onClick={() => onSelect(trigger.id)}
          aria-pressed={isSelected}
          title={trigger.agentName}
          className={joinClassNames('min-w-0 flex-auto cursor-pointer truncate border-0 bg-transparent p-0 text-left text-[14px] font-semibold', trigger.isEnabled ? 'text-ink' : 'text-body')}
        >
          {trigger.agentName}
        </button>
        <span className="flex shrink-0 items-center gap-2">
          <span aria-hidden="true" className={joinClassNames('w-6 text-right text-[12px] font-medium', trigger.isEnabled ? 'text-brand-strong' : 'text-muted')}>
            {trigger.isEnabled ? messages().schedule.on : messages().schedule.off}
          </span>
          <Switch checked={trigger.isEnabled} onChange={() => onToggle(trigger.id)} ariaLabel={messages().schedule.triggerFor(trigger.agentName)} />
        </span>
      </div>
      <div className="flex min-w-0 flex-col gap-0.5 pl-11">
        <span title={rawCronTooltip ?? trigger.description} className={joinClassNames('truncate text-[13px]', trigger.isEnabled ? 'text-body' : 'text-muted')}>
          {trigger.description}
        </span>
        {nextRunText && <span className="truncate text-[12px] text-muted">{nextRunText}</span>}
        {isSelected && trigger.cronExpression && (
          <span className="truncate pt-1 font-mono text-[11px] text-muted">
            {messages().schedule.cronTooltip(trigger.cronExpression)}
          </span>
        )}
      </div>
    </div>
  )
}

interface TriggersPanelProps {
  triggers: ScheduleTrigger[]
  selectedTriggerId: string | null
  onSelectTrigger: (triggerId: string) => void
  onToggleTrigger: (triggerId: string) => void
}

/**
 * Every trigger the user has as a card: agent, plain-language schedule, next run, and an On/Off switch.
 * The raw cron stays out of sight (tooltip, and detail once a card is selected). Turning one off pauses its runs.
 */
export function TriggersPanel({ triggers, selectedTriggerId, onSelectTrigger, onToggleTrigger }: TriggersPanelProps) {
  return (
    <section aria-labelledby="scheduler-triggers-heading" className="flex flex-col gap-3 rounded-2xl border border-line bg-surface p-[18px]">
      <h2 id="scheduler-triggers-heading" className="m-0 text-[16px] font-semibold">
        {messages().schedule.triggers}
      </h2>
      {triggers.length === 0 && <p className="m-0 text-[13px] text-body">{messages().schedule.noSchedulesYetScheduleAnAgent}</p>}
      {triggers.map((trigger) => (
        <TriggerRow key={trigger.id} trigger={trigger} isSelected={trigger.id === selectedTriggerId} onSelect={onSelectTrigger} onToggle={onToggleTrigger} />
      ))}
    </section>
  )
}
