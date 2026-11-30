import { useId } from 'react'
import type { ModelChoice } from '@/api/types'
import { Icon } from '@/components/ui'
import type { ModelOptionGroup } from '@/lib/modelChoices'
import { describeModelName, modelChoiceKey } from '@/lib/modelChoices'
import { modelProviderNames } from '@/lib/settings'
import { isJsonObject, readConfigText, type ConfigPath, type JsonObject } from './configPaths'
import { Field, hintClassName, inputClassName, RemoveButton } from './fields'
import { useInspector } from './InspectorContext'
import { messages } from '@/i18n'

/**
 * "Backup models" of a model step (`model.fallbacks`): when the main model's AI service is
 * down or busy, graphrt asks these in order. Only other connected services are offered, since
 * a backup on the same service goes down with it. The list keeps its order; ↑ ↓ change it.
 */

interface BackupModelsFieldProps {
  /** Path of the step's `model` mapping. */
  path: ConfigPath
  model: JsonObject
  groups: ModelOptionGroup[]
}

/** The step's backups as written; entries without a provider and a name are left out. */
export function readBackupModels(model: JsonObject): ModelChoice[] {
  const list = model.fallbacks
  if (!Array.isArray(list)) return []
  return list.flatMap((entry) => {
    if (!isJsonObject(entry)) return []
    const provider = readConfigText(entry, ['provider'])
    const name = readConfigText(entry, ['name'])
    return provider && name ? [{ provider, name } as ModelChoice] : []
  })
}

export function BackupModelsField({ path, model, groups }: BackupModelsFieldProps) {
  const { readOnly, setConfigValue } = useInspector()
  const addId = useId()
  const t = messages().nodes
  const backups = readBackupModels(model)
  const mainProvider = readConfigText(model, ['provider'])
  const chosen = new Set(backups.map(modelChoiceKey))
  const offered = groups
    .filter((group) => group.provider !== mainProvider)
    .map((group) => ({ ...group, choices: group.choices.filter((choice) => !chosen.has(modelChoiceKey(choice))) }))
    .filter((group) => group.choices.length > 0)

  const write = (next: ModelChoice[], what: string) => {
    const fallbacks = next.map((choice) => ({ provider: choice.provider, name: choice.name }))
    setConfigValue([...path, 'fallbacks'], fallbacks.length > 0 ? fallbacks : undefined, what)
  }
  const add = (key: string) => {
    const choice = offered.flatMap((group) => group.choices).find((candidate) => modelChoiceKey(candidate) === key)
    if (choice) write([...backups, choice], t.addedBackupModel(describeModelName(choice)))
  }
  const move = (index: number, by: -1 | 1) => {
    const target = index + by
    if (target < 0 || target >= backups.length) return
    const next = [...backups]
    ;[next[index], next[target]] = [next[target], next[index]]
    write(next, t.reorderedBackupModels)
  }
  const remove = (index: number) => write(backups.filter((_, position) => position !== index), t.removedBackupModel(describeModelName(backups[index])))

  const label = (choice: ModelChoice) => `${modelProviderNames[choice.provider] ?? choice.provider} · ${describeModelName(choice)}`
  const moveButtonClassName =
    'flex h-6 w-6 shrink-0 cursor-pointer items-center justify-center rounded-md border-0 bg-transparent text-muted hover:bg-chip hover:text-ink disabled:cursor-not-allowed disabled:opacity-40'

  return (
    <Field label={t.backupModels} htmlFor={addId} hint={backups.length > 0 || offered.length > 0 ? t.backupModelsHint : undefined}>
      {backups.length > 0 && (
        <ol aria-label={t.backupModels} className="m-0 flex list-none flex-col gap-1 p-0">
          {backups.map((choice, index) => (
            <li key={modelChoiceKey(choice)} className="flex min-w-0 items-center gap-1 rounded-lg border border-line bg-surface px-2 py-1 text-[13px] text-ink">
              <span className="w-4 shrink-0 text-[12px] text-muted">{index + 1}.</span>
              <span className="min-w-0 flex-1 truncate">{label(choice)}</span>
              <button type="button" aria-label={t.moveBackupUp(label(choice))} title={t.moveUp} disabled={readOnly || index === 0} onClick={() => move(index, -1)} className={moveButtonClassName}>
                <Icon name="arrowRight" size={12} className="-rotate-90" />
              </button>
              <button type="button" aria-label={t.moveBackupDown(label(choice))} title={t.moveDown} disabled={readOnly || index === backups.length - 1} onClick={() => move(index, 1)} className={moveButtonClassName}>
                <Icon name="arrowRight" size={12} className="rotate-90" />
              </button>
              <RemoveButton label={t.removeBackupModel(label(choice))} disabled={readOnly} onClick={() => remove(index)} />
            </li>
          ))}
        </ol>
      )}
      {offered.length > 0 ? (
        <select id={addId} value="" disabled={readOnly} onChange={(event) => add(event.target.value)} className={`${inputClassName} cursor-pointer`}>
          <option value="">{backups.length > 0 ? t.addAnotherBackupModel : t.addABackupModel}</option>
          {offered.map((group) => (
            <optgroup key={group.provider} label={group.label}>
              {group.choices.map((choice) => (
                <option key={modelChoiceKey(choice)} value={modelChoiceKey(choice)}>
                  {choice.provider} · {describeModelName(choice)}
                </option>
              ))}
            </optgroup>
          ))}
        </select>
      ) : (
        backups.length === 0 && <p className={hintClassName}>{t.connectAnotherServiceForBackups}</p>
      )}
    </Field>
  )
}
