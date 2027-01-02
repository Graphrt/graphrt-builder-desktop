import { useState } from 'react'
import { checkLocalCli, listProviderStatuses, setDefaultModel, setLocalCliEnabled, setLocalCliUsesOwnPlan } from '@/api/credentials'
import type { AvailableModel } from '@/api/modelCatalogTypes'
import type { LocalCliCheckResult, LocalCliProvider, LocalCliStatus, ModelChoice } from '@/api/types'
import { InstallPageLink } from '@/components/InstallPageLink'
import { Badge, Button, joinClassNames, StatusDot, type BadgeTone, type StatusDotTone, ModelProviderLogo, Select, Switch } from '@/components/ui'
import { describeLocalCliUsageNote, localCliDefaultModelName, localCliShortNames } from '@/lib/settings'
import { describeError } from '@/lib/agentDisplay'
import { describeLocalCliDetection, describeLocalCliSignIn, type LocalCliHintTone } from '@/lib/localCliDisplay'
import { describeModelName } from '@/lib/modelChoices'
import { cardStateClassNames, ConnectionCardFooter, statusBadgeTones } from './ConnectionCard'
import type { ModelConnection } from './modelConnections'
import { messages } from '@/i18n'

type CardAction = 'turnOn' | 'turnOff' | 'makeDefault' | 'check' | 'detect' | 'pickModel' | 'account'

interface LocalCliCardProps {
  connection: ModelConnection
  provider: LocalCliProvider
  localCli: LocalCliStatus
  /** The model new agents use, or null while no model is connected yet. */
  defaultModel: ModelChoice | null
  /** This CLI's models from `listAvailableModels`, or null while loading / when off. */
  models: AvailableModel[] | null
  /** Reloads provider statuses and the default model after a change. */
  onChanged: () => Promise<void>
}

const hintDotTones: Record<LocalCliHintTone, StatusDotTone> = { ok: 'ok', amber: 'amber', muted: 'paused' }

function describeCardStatus(connection: ModelConnection, localCli: LocalCliStatus): { label: string; tone: BadgeTone } {
  if (connection.state !== 'available') return { label: connection.connectedLabel, tone: statusBadgeTones[connection.state] }
  return { label: localCli.installed ? messages().connections.off : messages().connections.notInstalled, tone: 'neutral' }
}

/** The CLI's models as select options, "CLI default" first; just "CLI default" until the list arrives. */
function listModelOptions(provider: LocalCliProvider, models: AvailableModel[] | null): Array<{ name: string; label: string }> {
  const listedModels = (models ?? []).filter((model) => model.id !== localCliDefaultModelName)
  const defaultOption = { name: localCliDefaultModelName, label: describeModelName({ provider, name: localCliDefaultModelName }) }
  return [defaultOption, ...listedModels.map((model) => ({ name: model.id, label: model.displayName ?? model.id }))]
}

/**
 * Hook holding a CLI card's busy action, inline messages and the model picked before
 * "Use by default", plus a runner that reports failures in plain words.
 */
function useCardActions() {
  const [busyAction, setBusyAction] = useState<CardAction | null>(null)
  const [errorMessage, setErrorMessage] = useState<string | null>(null)
  const [checkResult, setCheckResult] = useState<LocalCliCheckResult | null>(null)

  async function runAction(action: CardAction, failurePrefix: string, work: () => Promise<void>) {
    setBusyAction(action)
    setErrorMessage(null)
    try {
      await work()
    } catch (actionError) {
      setErrorMessage(`${failurePrefix}: ${describeError(actionError)}`)
    } finally {
      setBusyAction(null)
    }
  }
  return { busyAction, errorMessage, checkResult, setCheckResult, runAction }
}

/**
 * One local CLI provider (Claude Code or Codex on this computer) on the AI models tab:
 * Experimental, opt-in. Shows what was detected (installed version or an install link,
 * the CLI's own sign-in state) and the plan-usage note; Turn on / Turn off, Check
 * connection (one tiny prompt, only on click), Use by default with a model choice, and
 * Detect again.
 */
export function LocalCliCard({ connection, provider, localCli, defaultModel, models, onChanged }: LocalCliCardProps) {
  const { busyAction, errorMessage, checkResult, setCheckResult, runAction } = useCardActions()
  const [pickedModelName, setPickedModelName] = useState(localCliDefaultModelName)
  const shortName = localCliShortNames[provider]
  const isOn = connection.state !== 'available'
  const isDefault = connection.state === 'default'
  const status = describeCardStatus(connection, localCli)
  const signInHint = describeLocalCliSignIn(provider, localCli)
  const selectedModelName = isDefault && defaultModel ? defaultModel.name : pickedModelName
  const modelOptions = listModelOptions(provider, models)
  const isListed = modelOptions.some((option) => option.name === selectedModelName)

  const turnOn = () => runAction('turnOn', messages().connections.couldNotTurnOnShortname(shortName), async () => {
    await setLocalCliEnabled(provider, true)
    await onChanged()
  })
  const turnOff = () => runAction('turnOff', messages().connections.couldNotTurnOffShortname(shortName), async () => {
    setCheckResult(null)
    await setLocalCliEnabled(provider, false)
    await onChanged()
  })
  const makeDefault = () => runAction('makeDefault', messages().connections.couldNotMakeShortnameTheDefault(shortName), async () => {
    await setDefaultModel({ provider, name: pickedModelName })
    await onChanged()
  })
  const checkConnection = () => runAction('check', messages().connections.couldNotCheckShortname(shortName), async () => {
    setCheckResult(null)
    setCheckResult(await checkLocalCli(provider))
  })
  const detectAgain = () => runAction('detect', messages().connections.couldNotLookForShortname(shortName), async () => {
    await listProviderStatuses(true)
    await onChanged()
  })
  const changeAccount = (usesOwnPlan: boolean) => runAction('account', messages().connections.couldNotChangeTheAccount, async () => {
    setCheckResult(null)
    await setLocalCliUsesOwnPlan(provider, usesOwnPlan)
    await onChanged()
  })
  const pickModel = (modelName: string) => {
    if (!isDefault) return setPickedModelName(modelName)
    void runAction('pickModel', messages().connections.couldNotChangeTheModel, async () => {
      await setDefaultModel({ provider, name: modelName })
      await onChanged()
    })
  }

  return (
    <div className={joinClassNames('flex h-full min-w-0 flex-col gap-2 rounded-[14px] border p-4', cardStateClassNames[connection.state])}>
      <div className="flex flex-col items-start gap-1.5">
        <b className="min-w-0 text-[14px] font-semibold [overflow-wrap:anywhere]">{connection.name}</b>
        <span className="flex flex-wrap gap-1">
          <Badge tone="amber">{messages().connections.experimental}</Badge>
          <Badge tone={status.tone}>{status.label}</Badge>
        </span>
      </div>
      <p className="m-0 flex flex-wrap items-center gap-x-1.5 text-[13px] leading-normal text-body">
        <span>{describeLocalCliDetection(localCli)}</span>
        {!localCli.installed && (
          <>
            <span aria-hidden="true">·</span>
            <InstallPageLink provider={provider} url={localCli.installUrl} label={messages().connections.howToInstallShortname(shortName)} />
          </>
        )}
      </p>
      {signInHint && (
        <p className="m-0 flex items-center gap-1.5 text-[13px] text-ink-2">
          <StatusDot tone={hintDotTones[signInHint.tone]} />
          {signInHint.text}
        </p>
      )}
      <p className="m-0 text-[12px] leading-normal text-muted">{describeLocalCliUsageNote(provider)}</p>
      {(localCli.planBehindGateway || localCli.usesOwnPlan) && (
        <div className="flex flex-col gap-1 rounded-lg border border-line px-2.5 py-2">
          <span className="flex items-start justify-between gap-3 text-[13px] font-medium text-ink-2">
            {messages().connections.useMyClaudePlan}
            <Switch checked={localCli.usesOwnPlan ?? false} onChange={(usesOwnPlan) => void changeAccount(usesOwnPlan)} ariaLabel={messages().connections.useMyClaudePlan} disabled={busyAction !== null} />
          </span>
          <span className="text-[12px] leading-normal text-muted">{localCli.usesOwnPlan ? messages().connections.callsGoToPlan : messages().connections.callsGoToGateway}</span>
        </div>
      )}
      {isOn && (
        <label className="flex flex-col gap-1 text-[12px] font-medium text-ink-2">
          {isDefault ? messages().connections.modelNewAgentsUse : messages().connections.model}
          <Select
            ariaLabel={messages().connections.shortnameModel(shortName)}
            value={selectedModelName}
            disabled={busyAction !== null}
            onChange={pickModel}
            options={[
              ...(isListed ? [] : [{ value: selectedModelName, label: describeModelName({ provider, name: selectedModelName }) }]),
              ...modelOptions.map((option) => ({ value: option.name, label: option.label })),
            ].map((option) => ({ ...option, icon: <ModelProviderLogo provider={provider} /> }))}
            className="h-8 rounded-lg px-2.5 text-[13px] font-normal"
          />
        </label>
      )}
      {checkResult && (
        <p aria-live="polite" className={joinClassNames('m-0 text-[13px] leading-normal', checkResult.ok ? 'text-ok-strong' : 'text-danger')}>
          {checkResult.message}
        </p>
      )}
      {errorMessage && (
        <p role="alert" className="m-0 text-[13px] leading-normal text-danger">
          {errorMessage}
        </p>
      )}
      <ConnectionCardFooter>
        {!isOn && localCli.installed && (
          <Button size="sm" variant="secondary" aria-label={messages().connections.turnOnShortname(shortName)} onClick={() => void turnOn()} disabled={busyAction !== null}>
            {busyAction === 'turnOn' ? messages().connections.turningOn : messages().connections.turnOn}
          </Button>
        )}
        {isOn && !isDefault && (
          <Button size="sm" variant="secondary" aria-label={messages().connections.useNameByDefault(connection.name)} onClick={() => void makeDefault()} disabled={busyAction !== null}>
            {busyAction === 'makeDefault' ? messages().connections.saving : messages().connections.useByDefault}
          </Button>
        )}
        {isOn && (
          <Button size="sm" variant="ghost" aria-label={messages().connections.checkShortnameConnection(shortName)} onClick={() => void checkConnection()} disabled={busyAction !== null}>
            {busyAction === 'check' ? messages().connections.checking : messages().connections.checkConnection}
          </Button>
        )}
        <span className="ml-auto flex items-center gap-1">
          {!isOn && (
            <Button size="sm" variant="ghost" aria-label={messages().connections.detectShortnameAgain(shortName)} onClick={() => void detectAgain()} disabled={busyAction !== null}>
              {busyAction === 'detect' ? messages().connections.looking : messages().connections.detectAgain}
            </Button>
          )}
          {isOn && (
            <Button size="sm" variant="ghost" aria-label={messages().connections.turnOffShortname(shortName)} onClick={() => void turnOff()} disabled={busyAction !== null} className="!text-danger hover:!bg-danger-tint">
              {busyAction === 'turnOff' ? messages().connections.turningOff : messages().connections.turnOff}
            </Button>
          )}
        </span>
      </ConnectionCardFooter>
    </div>
  )
}
