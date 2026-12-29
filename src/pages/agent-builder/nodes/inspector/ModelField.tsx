import { useId } from 'react'
import { useAvailableModels } from '@/hooks/useAvailableModels'
import { useProviderStatuses } from '@/hooks/useProviderStatuses'
import { toModelSelectGroups } from '@/components/modelSelectGroups'
import { buildModelOptionGroups, modelChoiceKey } from '@/lib/modelChoices'
import { BackupModelsField } from './BackupModelsField'
import { readConfigNumber, readConfigObject, readConfigText, type ConfigPath, type JsonObject } from './configPaths'
import { Field, inputClassName, NumberInput } from './fields'
import { useInspector } from './InspectorContext'
import { messages } from '@/i18n'
import { ModelProviderLogo, Select } from '@/components/ui'

/**
 * The model of a model step (`model: {provider, name, completion_params}`), picked from
 * the same choices as the rest of the app: every connected provider's chat models, the
 * default model first. A model the agent names that is not connected stays selectable.
 * Below it, the step's backup models (`model.fallbacks`, see BackupModelsField).
 */

interface ModelFieldProps {
  path?: ConfigPath
  /** Also show temperature and max tokens (`completion_params`). */
  showParams?: boolean
}

/**
 * `model` on `provider/name`. On another provider the `thinking` setting goes: it is DeepSeek's and Anthropic's
 * word (the one-click switch writes it for a step that was on deepseek-chat), and OpenAI does not know it.
 */
export function withProvider(model: JsonObject, provider: string, name: string): JsonObject {
  const next: JsonObject = { ...model, provider, name }
  const params = model.completion_params
  if (provider === model.provider || typeof params !== 'object' || params === null || Array.isArray(params) || !('thinking' in params)) return next
  const { thinking: _thinking, ...rest } = params
  if (Object.keys(rest).length > 0) next.completion_params = rest
  else delete next.completion_params
  return next
}

export function ModelField({ path = ['model'], showParams = false }: ModelFieldProps) {
  const { node, readOnly, setConfigValue } = useInspector()
  const selectId = useId()
  const { data: setup } = useProviderStatuses()
  const { data: catalog } = useAvailableModels()
  const model = readConfigObject(node.config, path)
  const provider = readConfigText(model, ['provider'])
  const name = readConfigText(model, ['name'])
  const currentKey = provider && name ? `${provider}:${name}` : ''
  const groups = setup ? buildModelOptionGroups(setup.defaultModel, setup.statuses, catalog) : []
  const isListed = groups.some((group) => group.choices.some((choice) => modelChoiceKey(choice) === currentKey))

  const pickModel = (key: string) => {
    const separator = key.indexOf(':')
    if (separator < 0) return
    const nextProvider = key.slice(0, separator)
    const nextName = key.slice(separator + 1)
    setConfigValue(path, withProvider(model, nextProvider, nextName), messages().nodes.setTheModelToNextname(nextName))
  }
  const setParam = (param: string, value: number | null, what: string) => {
    const params = readConfigObject(model, ['completion_params'])
    const { [param]: _old, ...rest } = params
    const nextParams = value === null ? rest : { ...rest, [param]: value }
    setConfigValue([...path, 'completion_params'], Object.keys(nextParams).length > 0 ? nextParams : undefined, what)
  }

  return (
    <>
      <Field label={messages().nodes.model} htmlFor={selectId} required error={currentKey ? null : messages().nodes.pickAModel}>
        <Select
          id={selectId}
          value={currentKey}
          disabled={readOnly}
          onChange={pickModel}
          placeholder={messages().nodes.chooseAModel}
          groups={[
            ...(currentKey && !isListed
              ? [{ label: '', options: [{ value: currentKey, label: `${provider} · ${name}${setup ? messages().nodes.notConnected : ''}`, icon: <ModelProviderLogo provider={provider} /> }] }]
              : []),
            ...toModelSelectGroups(groups),
          ]}
          className={`${inputClassName} cursor-pointer`}
        />
      </Field>
      {currentKey && <BackupModelsField path={path} model={model} groups={groups} />}
      {showParams && (
        <div className="grid grid-cols-2 gap-2">
          <Field label={messages().nodes.temperature}>
            <NumberInput ariaLabel={messages().nodes.temperature} wide value={readConfigNumber(model, ['completion_params', 'temperature'])} min={0} max={2} step={0.1} placeholder={messages().nodes.default} disabled={readOnly} onCommit={(value) => setParam('temperature', value, messages().nodes.setTheTemperature)} />
          </Field>
          <Field label={messages().nodes.maxTokens}>
            <NumberInput ariaLabel={messages().nodes.maxTokens} wide value={readConfigNumber(model, ['completion_params', 'max_tokens'])} min={1} step={1} placeholder={messages().nodes.default} disabled={readOnly} onCommit={(value) => setParam('max_tokens', value === null ? null : Math.round(value), messages().nodes.setMaxTokens)} />
          </Field>
        </div>
      )}
    </>
  )
}
