import { useId } from 'react'
import type { BuildModeOption, BuildModes } from '@/api/types'
import { joinClassNames } from '@/components/ui'
import { messages } from '@/i18n'
import { formatRupiahRange } from '@/lib/rupiah'

/** The words of a mode; a mode the app has no words for shows its id. */
function wordsOf(id: string): { label: string; hint: string } {
  const known = messages().newAgent.buildModes as Readonly<Record<string, { label: string; hint: string } | undefined>>
  return known[id] ?? { label: id, hint: '' }
}

/** What a build of `mode` costs, with or without example files. */
export function buildModeCost(mode: BuildModeOption, withExampleFiles: boolean): string {
  const [low, high] = withExampleFiles ? mode.estimateIdr.withExampleFiles : mode.estimateIdr.withoutExampleFiles
  return messages().newAgent.buildModeCost(formatRupiahRange(low, high))
}

/**
 * One choice of how the agent is built on Graphrt Credit (`build_modes.yaml`): the best result (Claude) or a lower
 * cost (Gemini), each with what a build costs, with or without example files. Nothing is shown when there is nothing
 * to choose (another model than Graphrt Credit, or the router does not serve the cheaper models yet).
 */
export function BuildModePicker({
  modes,
  selected,
  withExampleFiles,
  onSelect,
}: {
  modes: BuildModes | null
  selected: string | null
  withExampleFiles: boolean
  onSelect: (mode: string) => void
}) {
  const name = useId()
  if (!modes || modes.modes.length < 2) return null
  const current = selected ?? modes.default
  return (
    <fieldset className="m-0 flex flex-col gap-2 border-0 p-0">
      <legend className="mb-2 p-0 text-[13px] font-semibold text-ink-2">{messages().newAgent.buildModeTitle}</legend>
      <div className="grid grid-cols-[repeat(auto-fit,minmax(220px,1fr))] gap-2.5">
        {modes.modes.map((mode) => {
          const words = wordsOf(mode.id)
          const isSelected = mode.id === current
          return (
            <label
              key={mode.id}
              className={joinClassNames(
                'flex cursor-pointer items-start gap-2.5 rounded-xl border bg-surface px-3.5 py-3',
                isSelected ? 'border-teal' : 'border-line-strong hover:border-teal',
              )}
            >
              <input
                type="radio"
                name={name}
                value={mode.id}
                checked={isSelected}
                onChange={() => onSelect(mode.id)}
                className="mt-1 accent-teal"
              />
              <span className="flex flex-col gap-0.5">
                <span className="text-[14px] font-semibold text-ink">{words.label}</span>
                <span className="text-[12px] font-medium text-ink-2">{buildModeCost(mode, withExampleFiles)}</span>
                {words.hint && <span className="text-[12px] leading-normal text-muted">{words.hint}</span>}
              </span>
            </label>
          )
        })}
      </div>
    </fieldset>
  )
}
