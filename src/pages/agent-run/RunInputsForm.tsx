import { useId, useState, type FormEvent, type ReactNode } from 'react'
import type { RunInputs } from '@/api/runReviewTypes'
import type { FlowInput } from '@/api/types'
import { ListRowsInput } from './ListRowsInput'
import { RunFileInput } from './RunFileInput'
import { controlForInput, initialRunInputValues, isListRowsState, jsonTextToListRows, listRowsToJsonText, parseRunInputValues, runInputLabel, type RunInputValue, type RunInputValues } from './runInputValues'
import { messages } from '@/i18n'
import { Select } from '@/components/ui'

interface RunInputsFormProps {
  inputs: FlowInput[]
  /** Inputs of the agent's latest run, used to prefill the form; null when it never ran. */
  lastInputs: RunInputs | null
  isStarting: boolean
  onStart: (inputs: RunInputs) => void
  /** A choice that goes with the inputs (watching a browser test), shown above the Start button. */
  extra?: ReactNode
}

const switchViewClassNames = 'cursor-pointer border-0 bg-transparent p-0 text-[12px] font-medium text-brand-strong hover:underline'

const fieldClassNames =
  'box-border w-full rounded-[10px] border border-line-strong bg-surface px-3 text-[14px] text-ink outline-none focus:border-ink'

export function InputControl({ input, value, onChange }: { input: FlowInput; value: RunInputValue; onChange: (value: RunInputValue) => void }) {
  const inputId = useId()
  const control = controlForInput(input)
  const labelText = runInputLabel(input)

  if (control === 'checkbox') {
    return (
      <label className="flex cursor-pointer items-center gap-2.5">
        <input type="checkbox" checked={value === true} onChange={(event) => onChange(event.target.checked)} className="size-[18px] cursor-pointer accent-ink" />
        {labelText}
      </label>
    )
  }
  if (control === 'file' || control === 'file-list') {
    const paths = Array.isArray(value) ? value : typeof value === 'string' && value !== '' ? [value] : []
    return (
      <div role="group" aria-label={labelText} className="flex flex-col gap-1.5">
        <span className="text-[12px] font-medium text-ink-2">{labelText}</span>
        <RunFileInput
          label={input.label}
          multiple={control === 'file-list'}
          paths={paths}
          onChange={(nextPaths) => onChange(control === 'file' ? (nextPaths[0] ?? '') : nextPaths)}
        />
      </div>
    )
  }
  if (isListRowsState(value)) {
    return (
      <div role="group" aria-label={labelText} className="flex flex-col gap-1.5">
        <span className="flex items-baseline justify-between gap-3">
          <span className="text-[12px] font-medium text-ink-2">{labelText}</span>
          <button type="button" onClick={() => onChange(listRowsToJsonText(value))} className={switchViewClassNames}>
            {messages().agentRun.editAsText}
          </button>
        </span>
        <ListRowsInput columns={value.columns} rows={value.rows} onChange={(rows) => onChange({ columns: value.columns, rows })} />
      </div>
    )
  }
  const textValue = typeof value === 'string' ? value : ''
  // JSON text that is a list of simple records can go (back) to rows.
  const listRows = control === 'json' ? jsonTextToListRows(input, textValue) : null
  return (
    <div className="flex flex-col gap-1.5">
      <span className="flex items-baseline justify-between gap-3">
        <label htmlFor={inputId} className="text-[12px] font-medium text-ink-2">
          {labelText}
        </label>
        {listRows && (
          <button type="button" onClick={() => onChange(listRows)} className={switchViewClassNames}>
            {messages().agentRun.showAsRows}
          </button>
        )}
      </span>
      {control === 'select' && (
        <Select id={inputId} value={textValue} required={input.required} onChange={onChange} options={(input.options ?? []).map((option) => ({ value: option, label: option }))} className={`h-10 ${fieldClassNames}`} />
      )}
      {(control === 'textarea' || control === 'json') && (
        <textarea
          id={inputId}
          rows={control === 'json' ? 4 : 3}
          value={textValue}
          required={input.required}
          spellCheck={control !== 'json'}
          onChange={(event) => onChange(event.target.value)}
          className={`resize-y py-2.5 leading-normal ${control === 'json' ? 'font-mono text-[13px]' : ''} ${fieldClassNames}`}
        />
      )}
      {(control === 'text' || control === 'number') && (
        <input
          id={inputId}
          type={control === 'number' ? 'number' : 'text'}
          value={textValue}
          required={input.required}
          onChange={(event) => onChange(event.target.value)}
          className={`h-10 ${fieldClassNames}`}
        />
      )}
    </div>
  )
}

/**
 * The test's inputs, built from the flow's start variables (label, required, a control per
 * graphrt type) and prefilled from the last run. Start stays disabled while a required input
 * is empty or a value cannot be read.
 */
export function RunInputsForm({ inputs, lastInputs, isStarting, onStart, extra }: RunInputsFormProps) {
  const [values, setValues] = useState<RunInputValues>(() => initialRunInputValues(inputs, lastInputs))
  const { inputs: parsedInputs, problems } = parseRunInputValues(inputs, values)

  const submitInputs = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    if (problems.length === 0 && !isStarting) onStart(parsedInputs)
  }

  return (
    <form aria-label={messages().agentRun.testInputs} onSubmit={submitInputs} className="flex flex-col gap-3.5 rounded-2xl border border-line bg-surface p-5">
      <div className="flex flex-col gap-1">
        <h2 className="m-0 text-[18px] font-semibold">{messages().agentRun.whatShouldTheTestUse}</h2>
        <span className="text-[13px] text-body">
          {inputs.length === 0 ? messages().agentRun.thisAgentNeedsNoInputs : lastInputs ? messages().agentRun.filledInFromTheLastRun : messages().agentRun.theseGoToTheFirstStep}
        </span>
      </div>
      {inputs.map((input) => (
        <InputControl key={input.name} input={input} value={values[input.name] ?? ''} onChange={(value) => setValues((current) => ({ ...current, [input.name]: value }))} />
      ))}
      {problems.length > 0 && <p className="m-0 text-[12px] text-amber-strong">{problems.join(' · ')}</p>}
      {extra}
      <div>
        <button
          type="submit"
          disabled={problems.length > 0 || isStarting}
          className="h-10 cursor-pointer rounded-[9px] border-0 bg-ink px-[18px] text-[14px] font-semibold text-inverse hover:bg-ink-2 disabled:cursor-not-allowed disabled:opacity-50"
        >
          {isStarting ? messages().agentRun.starting : messages().agentRun.startTheTest}
        </button>
      </div>
    </form>
  )
}
