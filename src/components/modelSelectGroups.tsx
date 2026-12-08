import type { ModelChoice } from '@/api/types'
import { ModelProviderLogo, type SelectGroup, type SelectOption } from '@/components/ui'
import { describeCompactModelChoice, modelChoiceKey, type ModelOptionGroup } from '@/lib/modelChoices'

/** One model as a `Select` option: the provider's logo, then the model's name (a local CLI's reads "Claude Code · CLI default"). */
export function modelSelectOption(choice: ModelChoice, groupLabel?: string): SelectOption {
  return { value: modelChoiceKey(choice), label: describeCompactModelChoice(choice), icon: <ModelProviderLogo provider={choice.provider} />, keywords: groupLabel }
}

/** The model picker's groups as `Select` groups: one titled group per provider, each model with its provider's logo. */
export function toModelSelectGroups(groups: ModelOptionGroup[]): SelectGroup[] {
  return groups.map((group) => ({
    label: group.note ? `${group.label} (${group.note})` : group.label,
    options: group.choices.map((choice) => modelSelectOption(choice, group.label)),
  }))
}
