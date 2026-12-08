import { useState } from 'react'
import { Link } from 'react-router-dom'
import { setDefaultModel } from '@/api/credentials'
import { useAvailableModels } from '@/hooks/useAvailableModels'
import { useProviderStatuses } from '@/hooks/useProviderStatuses'
import { describeError } from '@/lib/agentDisplay'
import { toModelSelectGroups } from '@/components/modelSelectGroups'
import { buildModelOptionGroups, modelChoiceKey } from '@/lib/modelChoices'
import { connectionsTabPath } from '@/routes'
import { ActionRow, SelectRow, settingsButtonClassNames } from './SettingRows'
import { useT } from '@/i18n'

/**
 * "Default AI model for new agents", stored with `setDefaultModel` (the same default the
 * Connections screen marks). Offers every chat model each connected provider reports
 * for its key (the recommended one while loading or when the provider can't be reached).
 */
export function DefaultModelRow() {
  const providerSetupState = useProviderStatuses()
  const availableModelsState = useAvailableModels()
  const [saveErrorMessage, setSaveErrorMessage] = useState<string | null>(null)
  const providerSetup = providerSetupState.data
  const t = useT().settings
  const title = t.defaultModel

  if (!providerSetup) {
    const status = providerSetupState.error ? t.couldNotLoadModels(describeError(providerSetupState.error)) : t.loadingEllipsis
    return <ActionRow title={title} description={status} action={null} />
  }

  if (!providerSetup.defaultModel) {
    return (
      <ActionRow
        title={title}
        description={t.noModelConnectedYet}
        action={
          <Link to={connectionsTabPath('models')} className={`${settingsButtonClassNames} inline-flex h-[34px] items-center rounded-lg px-3 no-underline !text-ink`}>
            {t.connectAModel}
          </Link>
        }
      />
    )
  }
  const defaultModel = providerSetup.defaultModel

  const modelGroups = buildModelOptionGroups(defaultModel, providerSetup.statuses, availableModelsState.data)
  const choices = modelGroups.flatMap((group) => group.choices)

  async function selectModel(key: string) {
    const choice = choices.find((candidate) => modelChoiceKey(candidate) === key)
    if (!choice) return
    setSaveErrorMessage(null)
    try {
      await setDefaultModel(choice)
      await providerSetupState.reload()
    } catch (saveError) {
      setSaveErrorMessage(t.couldNotChangeDefaultModel(describeError(saveError)))
    }
  }

  return (
    <>
      <SelectRow
        title={title}
        description={t.defaultModelHint}
        value={modelChoiceKey(defaultModel)}
        options={choices.map(modelChoiceKey)}
        groups={toModelSelectGroups(modelGroups)}
        onSelect={(key) => void selectModel(key)}
      />
      {saveErrorMessage && (
        <p role="alert" className="m-0 text-[13px] text-danger">
          {saveErrorMessage}
        </p>
      )}
    </>
  )
}

// Re-exported for existing imports of the Settings row's helpers.
export { describeModelChoice, listDefaultModelChoices } from '@/lib/modelChoices'
