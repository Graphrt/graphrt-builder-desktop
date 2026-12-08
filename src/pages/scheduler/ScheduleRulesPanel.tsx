import { useId, useState } from 'react'
import { hasRealBackend } from '@/api/client'
import { concurrencyOptions, ifMacAsleepOptions } from '@/lib/scheduleCalendar'
import { missedRunPolicyByOption, toMissedRunPolicy } from '@/lib/schedule'
import { useScheduleRules } from './useScheduleRules'
import { messages } from '@/i18n'
import { Select, StrokeIcon, Switch, joinClassNames } from '@/components/ui'

const fieldLabelClassNames = 'text-[13px] font-medium text-ink'
const fieldHintClassNames = 'm-0 text-[12px] leading-snug text-muted'
const fieldControlClassNames = 'box-border h-10 rounded-[10px] border border-line-strong bg-surface text-[14px] text-ink'

function findMissedRunOption(policy: string): string {
  return ifMacAsleepOptions.find((option) => missedRunPolicyByOption[option] === policy) ?? ifMacAsleepOptions[0]
}

/** The design's choices, plus the stored limit when it is not one of them (set elsewhere). */
function listConcurrencyChoices(maxConcurrentRuns: number) {
  const isKnown = concurrencyOptions.some((option) => option.maxConcurrentRuns === maxConcurrentRuns)
  return isKnown ? concurrencyOptions : [...concurrencyOptions, { label: messages().schedule.upTo(maxConcurrentRuns), maxConcurrentRuns }]
}

/**
 * Quiet hours are part of the design but nothing enforces them yet, so only the browser
 * preview shows the field; the desktop app does not offer a rule it would not keep.
 */
function QuietHoursPreviewField() {
  const [quietHours, setQuietHours] = useState('21:00 to 07:00')
  return (
    <label className="flex flex-col gap-1.5">
      <span className={fieldLabelClassNames}>{messages().schedule.quietHoursNothingSendsToOther}</span>
      <input type="text" value={quietHours} onChange={(event) => setQuietHours(event.target.value)} className={`${fieldControlClassNames} px-3`} />
    </label>
  )
}

/**
 * Rules that apply to every schedule, collapsed to a one-line summary by default so the page stays calm.
 * Each rule is stored and enforced: the missed-run default and keep-awake are app settings, the concurrency
 * limit is a scheduler rule.
 */
export function ScheduleRulesPanel() {
  const { values, error, saveRule } = useScheduleRules()
  const [isOpen, setIsOpen] = useState(false)
  const bodyId = useId()
  const maxConcurrentRuns = values?.maxConcurrentRuns ?? concurrencyOptions[0].maxConcurrentRuns
  const missedRunOption = findMissedRunOption(values?.missedRunDefaultPolicy ?? 'run_once')
  const concurrencyLabel = listConcurrencyChoices(maxConcurrentRuns).find((option) => option.maxConcurrentRuns === maxConcurrentRuns)?.label ?? String(maxConcurrentRuns)

  return (
    <section aria-labelledby="scheduler-rules-heading" className="rounded-2xl border border-line bg-surface">
      <button
        type="button"
        aria-expanded={isOpen}
        aria-controls={bodyId}
        onClick={() => setIsOpen((current) => !current)}
        className="flex w-full cursor-pointer items-center gap-3 rounded-2xl border-0 bg-transparent p-[18px] text-left text-inherit"
      >
        <span className="flex min-w-0 flex-auto flex-col gap-1">
          <h2 id="scheduler-rules-heading" className="m-0 text-[16px] font-semibold">
            {messages().schedule.rulesForEverySchedule}
          </h2>
          <span className="truncate text-[12px] text-muted">{isOpen ? messages().schedule.rulesSubtitle : messages().schedule.rulesSummary(missedRunOption, concurrencyLabel)}</span>
        </span>
        <StrokeIcon size={16} className={joinClassNames('shrink-0 text-muted transition-transform', isOpen && 'rotate-180')}>
          <path d="m6 9 6 6 6-6" />
        </StrokeIcon>
      </button>
      {isOpen && (
        <div id={bodyId} className="flex flex-col gap-5 border-t border-line p-[18px]">
          <div className="flex flex-col gap-1.5">
            <label htmlFor="missed-run-rule" className={fieldLabelClassNames}>
              {messages().schedule.ifTheComputerWasAsleep}
            </label>
            <Select
              id="missed-run-rule"
              value={missedRunOption}
              disabled={!values}
              ariaDescribedBy="missed-run-rule-hint"
              onChange={(option) => void saveRule('missedRunDefaultPolicy', toMissedRunPolicy(option))}
              options={ifMacAsleepOptions.map((option) => ({ value: option, label: option }))}
              className={`${fieldControlClassNames} px-2.5`}
            />
            <p id="missed-run-rule-hint" className={fieldHintClassNames}>
              {messages().schedule.newSchedulesStartWithThisEach}
            </p>
          </div>
          {!hasRealBackend() && <QuietHoursPreviewField />}
          <div className="flex flex-col gap-1.5">
            <label htmlFor="concurrency-rule" className={fieldLabelClassNames}>
              {messages().schedule.agentsRunningAtTheSameTime}
            </label>
            <Select
              id="concurrency-rule"
              value={String(maxConcurrentRuns)}
              disabled={!values}
              ariaDescribedBy="concurrency-rule-hint"
              onChange={(count) => void saveRule('maxConcurrentRuns', Number(count))}
              options={listConcurrencyChoices(maxConcurrentRuns).map((option) => ({ value: String(option.maxConcurrentRuns), label: option.label }))}
              className={`${fieldControlClassNames} px-2.5`}
            />
            <p id="concurrency-rule-hint" className={fieldHintClassNames}>
              {messages().schedule.aScheduleThatComesDueBeyond}
            </p>
          </div>
          <div className="flex items-start justify-between gap-4">
            <div className="flex min-w-0 flex-col gap-1">
              <span className={fieldLabelClassNames}>
                {messages().schedule.keepTheComputerAwakeWhileAn}
              </span>
              <p className={fieldHintClassNames}>{messages().schedule.keepAwakeHint}</p>
            </div>
            <Switch
              checked={values?.keepAwakeWhileRunning ?? true}
              disabled={!values}
              onChange={(checked) => void saveRule('keepAwakeWhileRunning', checked)}
              ariaLabel={messages().schedule.keepTheComputerAwakeWhileAn}
            />
          </div>
        </div>
      )}
      {error && (
        <p role="alert" className="m-0 px-[18px] pb-[18px] text-[13px] text-danger">
          {messages().schedule.couldNotSaveTheRule}{' '}{error.message}
        </p>
      )}
    </section>
  )
}
