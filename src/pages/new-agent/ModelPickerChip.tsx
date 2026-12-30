import { useState } from 'react'
import { Link } from 'react-router-dom'
import { listProviderStatuses, setDefaultModel } from '@/api/credentials'
import { getDefaultModelClosing, type ClosingModel } from '@/api/modelLifecycle'
import type { ModelChoice } from '@/api/types'
import { useAsyncData } from '@/hooks/useAsyncData'
import { useAvailableModels } from '@/hooks/useAvailableModels'
import { useDefaultModel, useReloadOnDefaultModelChange } from '@/hooks/useDefaultModel'
import { describeError } from '@/lib/agentDisplay'
import { toModelSelectGroups } from '@/components/modelSelectGroups'
import { buildModelOptionGroups, modelChoiceKey } from '@/lib/modelChoices'
import { connectionsTabPath } from '@/routes'
import { messages } from '@/i18n'
import { Select } from '@/components/ui'

const chipClassNames = 'flex h-[30px] items-center gap-1.5 rounded-lg bg-canvas px-2.5 text-[13px] text-ink-2'

/**
 * The model the builder really uses: the saved default, or, once its vendor shut it down, the model the list names
 * for it (as `credentials::working_default_model` in the backend). The saved setting is not changed: the note next
 * to the picker says why and offers the switch.
 */
export function modelInUse(defaultModel: ModelChoice, closing: ClosingModel | null): ModelChoice {
  const isThisModel = closing && closing.provider === defaultModel.provider && closing.model === defaultModel.name
  return isThisModel && closing.closed ? { provider: defaultModel.provider, name: closing.replacement } : defaultModel
}

/**
 * The model new agents use, shown as a chip under the prompt. It is a picker listing,
 * per connected provider, every chat model the provider offers for the stored key
 * (asked from the provider; the recommended model while loading or if that fails). Changing it updates the default
 * (the same setting as Settings › Default AI model). It shows {@link modelInUse}: after the closing day of the saved
 * default, the model used in its place. With no provider it links to Connections.
 */
export function ModelPickerChip({ label = messages().newAgent.modelForNewAgents }: { label?: string }) {
  const defaultModelState = useDefaultModel()
  const statusesState = useAsyncData(() => listProviderStatuses(), [])
  const availableModelsState = useAvailableModels()
  // Without it the saved default is shown, as before the closing day.
  const closingState = useAsyncData(() => getDefaultModelClosing().catch(() => null), [])
  useReloadOnDefaultModelChange(closingState.reload)
  const [isSaving, setIsSaving] = useState(false)
  const [saveErrorMessage, setSaveErrorMessage] = useState<string | null>(null)
  const defaultModel = defaultModelState.data

  if (defaultModelState.isLoading) return <span className={chipClassNames}>{messages().newAgent.checkingModel}</span>
  if (!defaultModel) {
    return (
      <span className={chipClassNames}>
        <Link to={connectionsTabPath('models')} className="font-medium">
          {defaultModelState.error ? messages().newAgent.couldNotCheckTheModel : messages().newAgent.connectAModel}
        </Link>
      </span>
    )
  }

  const shownModel = modelInUse(defaultModel, closingState.data ?? null)
  const groups = buildModelOptionGroups(shownModel, statusesState.data ?? [], availableModelsState.data)
  const choices = groups.flatMap((group) => group.choices)

  async function selectModel(choiceKey: string) {
    const choice = choices.find((candidate) => modelChoiceKey(candidate) === choiceKey)
    if (!choice || choiceKey === modelChoiceKey(shownModel)) return
    setIsSaving(true)
    setSaveErrorMessage(null)
    try {
      await setDefaultModel(choice)
      await defaultModelState.reload()
    } catch (saveError) {
      setSaveErrorMessage(messages().newAgent.couldNotChangeTheModelReason(describeError(saveError)))
    } finally {
      setIsSaving(false)
    }
  }

  return (
    <span className="flex items-center gap-2">
      <label className={`${chipClassNames} cursor-pointer pr-1`}>
        <span className="sr-only">{label}</span>
        <Select
          value={modelChoiceKey(shownModel)}
          onChange={(key) => void selectModel(key)}
          disabled={isSaving}
          groups={toModelSelectGroups(groups)}
          popoverMinWidth={300}
          className="h-[30px] w-auto max-w-[260px] border-0 bg-transparent px-1.5 text-[13px] text-ink-2 hover:bg-chip"
        />
      </label>
      {saveErrorMessage && (
        <span role="alert" className="text-[12px] text-danger">
          {saveErrorMessage}
        </span>
      )}
    </span>
  )
}
