import { getHost } from '@/host'
import { useState } from 'react'
import { deleteApiKey, setApiKey, setDefaultModel } from '@/api/credentials'
import type { ModelChoice, ModelProvider } from '@/api/types'
import { Button } from '@/components/ui'
import { connectionCategoryTitles } from '@/pages/connections/modelCardTemplates'
import { isLocalCliProvider, primaryLocalCliProviders } from '@/lib/settings'
import { useAvailableModels } from '@/hooks/useAvailableModels'
import { describeError } from '@/lib/agentDisplay'
import { getCredentialStoreName } from '@/lib/platform'
import { recommendedModelFor } from '@/lib/modelChoices'
import { ConnectionCard } from './ConnectionCard'
import { ConnectionsNotice, ConnectionsSection } from './ConnectionsSection'
import { LocalCliCard } from './LocalCliCard'
import { MoreLocalCliSection } from './MoreLocalCliSection'
import { countConnectedModels, type ModelConnection } from './modelConnections'
import { OllamaCard } from './OllamaCard'
import { ProviderKeyForm } from './ProviderKeyForm'
import { AzureOpenAiForm } from './AzureOpenAiForm'
import { BedrockForm } from './BedrockForm'
import { messages } from '@/i18n'
import { graphrtCreditUsesAccount } from '@/api/graphrtCredit'
import { useAsyncData } from '@/hooks/useAsyncData'
import { useGraphrtCreditBalance } from '@/hooks/useGraphrtCreditBalance'
import { LowCreditBanner } from '@/components/credit/LowCreditBanner'
import { GraphrtCreditCard } from './GraphrtCreditCard'
import { GraphrtCreditForm } from './GraphrtCreditForm'
import { DefaultModelClosingNotice } from '@/components/models/ClosingModelNotices'

/** Same column rule as the Apps grid, so cards line up across tabs; every row as tall as the tallest card. */
export const connectionCardGridClassNames = 'grid auto-rows-fr grid-cols-[repeat(auto-fill,minmax(260px,1fr))] gap-3'

interface KeyActionsProps {
  connection: ModelConnection
  /** Instead of "Replace key": Azure OpenAI edits its whole connection ("Edit"). */
  replaceLabel?: string
  isRemoving: boolean
  isMakingDefault: boolean
  onReplace: () => void
  onRemove: () => void
  onMakeDefault: () => void
}

/**
 * Buttons at the bottom of a connected provider card: "Use by default" when it is not the
 * default model's provider, "Replace key", and "Remove" pushed to the right, when it has a
 * key in the keychain. The default card's badge already says it is the default.
 */
function KeyActions({ connection, replaceLabel, isRemoving, isMakingDefault, onReplace, onRemove, onMakeDefault }: KeyActionsProps) {
  const canMakeDefault = connection.state === 'connected'
  return (
    <>
      {canMakeDefault && (
        <Button size="sm" variant="secondary" aria-label={messages().connections.useNameByDefault(connection.name)} onClick={onMakeDefault} disabled={isMakingDefault}>
          {isMakingDefault ? messages().connections.saving : messages().connections.useByDefault}
        </Button>
      )}
      {connection.usesApiKey && (
        <span className="ml-auto flex items-center gap-1">
          <Button size="sm" variant="ghost" aria-label={replaceLabel ? `${replaceLabel} ${connection.name}` : messages().connections.replaceKeyName(connection.name)} onClick={onReplace}>
            {replaceLabel ?? messages().connections.replaceKey}
          </Button>
          <Button size="sm" variant="ghost" aria-label={messages().connections.removeKeyName(connection.name)} onClick={onRemove} disabled={isRemoving} className="!text-danger hover:!bg-danger-tint">
            {isRemoving ? messages().connections.removing : messages().connections.remove}
          </Button>
        </span>
      )}
    </>
  )
}

/** Where "Connect a model" takes you: an AI app already on this computer first, else the key cards. */
const recommendedTargetIds = { localCli: 'connections-local-cli', keyedCards: 'connections-model-cards' } as const

/** Shown instead of an error while no model is connected: what a model is for and where to connect one. */
function NoModelYet({ hasLocalCli }: { hasLocalCli: boolean }) {
  const showChoices = () => {
    const target = document.getElementById(hasLocalCli ? recommendedTargetIds.localCli : recommendedTargetIds.keyedCards)
    target?.scrollIntoView({ behavior: 'smooth', block: 'start' })
    target?.querySelector<HTMLElement>('button, a')?.focus({ preventScroll: true })
  }
  return (
    <div role="region" aria-labelledby="connections-no-model-h" className="flex flex-col items-start gap-3 rounded-xl border border-line bg-surface p-5">
      <h3 id="connections-no-model-h" className="m-0 text-[15px] font-semibold">
        {messages().connections.noModelYetTitle}
      </h3>
      <p className="m-0 max-w-[640px] text-[13px] leading-normal text-muted">{getHost().kind === 'web' ? messages().connections.studioNoModelYetBody : messages().connections.noModelYetBody}</p>
      <Button onClick={showChoices}>{messages().connections.connectAModel}</Button>
    </div>
  )
}

interface ModelProvidersSectionProps {
  connections: ModelConnection[] | null
  /** The stored default model; null while loading and while no model is connected yet. */
  defaultModel: ModelChoice | null
  loadError: Error | null
  /** Reloads provider statuses after a key changed. */
  onKeysChanged: () => Promise<void>
}

/**
 * The AI models tab of screen 21: one card per provider, the default one highlighted, backed by the keychain commands: Add key / Replace key open
 * a popup that calls `setApiKey` (Azure OpenAI and Amazon Bedrock get their own popups, which
 * check before saving); Remove calls `deleteApiKey`. Cards never grow a form inside them. Below them, the
 * Experimental local CLIs (Claude Code, Codex on this computer) get their own cards, and
 * the other CLIs follow under "More AI tools on this computer" (found ones first, the
 * rest collapsed under "Other AI tools you can use").
 */
export function ModelProvidersSection({ connections, defaultModel, loadError, onKeysChanged }: ModelProvidersSectionProps) {
  const availableModelsState = useAvailableModels()
  const creditBalanceState = useGraphrtCreditBalance()
  const creditAccountState = useAsyncData(graphrtCreditUsesAccount, [])
  const [editingProvider, setEditingProvider] = useState<ModelProvider | null>(null)
  const [removingProvider, setRemovingProvider] = useState<ModelProvider | null>(null)
  const [removeErrorMessage, setRemoveErrorMessage] = useState<string | null>(null)
  const [defaultingProvider, setDefaultingProvider] = useState<ModelProvider | null>(null)

  /** New agents use this provider's recommended model from now on. */
  async function makeDefault(connection: ModelConnection) {
    setDefaultingProvider(connection.provider)
    setRemoveErrorMessage(null)
    try {
      await setDefaultModel(recommendedModelFor(connection.provider, connection.azureOpenai, connection.bedrock))
      await onKeysChanged()
    } catch (defaultError) {
      setRemoveErrorMessage(messages().connections.couldNotMakeNameTheDefault(connection.name, describeError(defaultError)))
    } finally {
      setDefaultingProvider(null)
    }
  }

  async function saveKey(provider: ModelProvider, apiKey: string) {
    await setApiKey(provider, apiKey)
    await onKeysChanged()
    setEditingProvider(null)
  }

  /** After Azure OpenAI or Amazon Bedrock was connected or edited: its deployments or models are new models to pick. */
  async function finishCheckedConnection() {
    await onKeysChanged()
    await availableModelsState.reload()
    setEditingProvider(null)
  }

  async function removeKey(connection: ModelConnection) {
    setRemovingProvider(connection.provider)
    setRemoveErrorMessage(null)
    try {
      await deleteApiKey(connection.provider)
      await onKeysChanged()
      if (connection.provider === 'graphrt') await Promise.all([creditBalanceState.reload(), creditAccountState.reload()])
    } catch (removeError) {
      setRemoveErrorMessage(messages().connections.couldNotRemoveTheNameKey(connection.name, describeError(removeError)))
    } finally {
      setRemovingProvider(null)
    }
  }

  function renderCard(connection: ModelConnection) {
    if (connection.provider === 'graphrt') {
      return (
        <GraphrtCreditCard
          key={connection.id}
          connection={connection}
          balance={creditBalanceState.data}
          isBalanceLoading={creditBalanceState.isLoading}
          balanceError={creditBalanceState.error}
          usesAccount={creditAccountState.data === true}
          isMakingDefault={defaultingProvider === connection.provider}
          isRemoving={removingProvider === connection.provider}
          onSetUp={() => setEditingProvider(connection.provider)}
          onMakeDefault={() => void makeDefault(connection)}
          onRemove={() => void removeKey(connection)}
          onBalanceChanged={() => void creditBalanceState.reload()}
        />
      )
    }
    if (connection.provider === 'ollama') return <OllamaCard key={connection.id} connection={connection} defaultModel={defaultModel} onChanged={onKeysChanged} />
    const hasStoredKey = connection.usesApiKey && connection.state !== 'available'
    const hasActions = hasStoredKey || connection.state === 'connected'
    const footer = hasActions ? (
      <KeyActions
        connection={connection}
        replaceLabel={connection.provider === 'azure-openai' || connection.provider === 'bedrock' ? messages().connections.azureEditDeployments : undefined}
        isRemoving={removingProvider === connection.provider}
        isMakingDefault={defaultingProvider === connection.provider}
        onReplace={() => setEditingProvider(connection.provider)}
        onRemove={() => void removeKey(connection)}
        onMakeDefault={() => void makeDefault(connection)}
      />
    ) : undefined
    return <ConnectionCard key={connection.id} connection={connection} onSetUp={() => setEditingProvider(connection.provider)} footer={footer} />
  }

  /** The popup of the card being set up or edited: one per provider kind, never inside the card. */
  function renderSetupDialog() {
    const connection = connections?.find((candidate) => candidate.provider === editingProvider)
    if (!connection) return null
    const close = () => setEditingProvider(null)
    if (connection.provider === 'graphrt') {
      return (
        <GraphrtCreditForm
          isReplacing={connection.state !== 'available'}
          onConnected={async () => {
            await onKeysChanged()
            await Promise.all([creditBalanceState.reload(), creditAccountState.reload()])
            await availableModelsState.reload()
            setEditingProvider(null)
          }}
          onCancel={close}
        />
      )
    }
    if (connection.provider === 'azure-openai') return <AzureOpenAiForm saved={connection.azureOpenai} onConnected={finishCheckedConnection} onCancel={close} />
    if (connection.provider === 'bedrock') return <BedrockForm saved={connection.bedrock} onConnected={finishCheckedConnection} onCancel={close} />
    return (
      <ProviderKeyForm
        providerName={connection.name}
        isReplacing={connection.state !== 'available'}
        onSave={(apiKey) => saveKey(connection.provider, apiKey)}
        onCancel={close}
      />
    )
  }

  /** After a CLI was turned on or off: statuses, the default and its model list may all change. */
  async function reloadAfterLocalCliChange() {
    await onKeysChanged()
    await availableModelsState.reload()
  }

  function renderLocalCliCard(connection: ModelConnection) {
    if (!isLocalCliProvider(connection.provider) || !connection.localCli) return null
    const providerModels = availableModelsState.data?.find((list) => list.provider === connection.provider)?.models ?? null
    return (
      <LocalCliCard
        key={connection.id}
        connection={connection}
        provider={connection.provider}
        localCli={connection.localCli}
        defaultModel={defaultModel}
        models={providerModels}
        onChanged={reloadAfterLocalCliChange}
      />
    )
  }

  const keyedConnections = connections?.filter((connection) => !isLocalCliProvider(connection.provider)) ?? []
  const isPrimaryLocalCli = (connection: ModelConnection) => (primaryLocalCliProviders as readonly string[]).includes(connection.provider)
  const localCliConnections = connections?.filter((connection) => isLocalCliProvider(connection.provider) && isPrimaryLocalCli(connection)) ?? []
  const moreLocalCliConnections = connections?.filter((connection) => isLocalCliProvider(connection.provider) && !isPrimaryLocalCli(connection)) ?? []

  return (
    <ConnectionsSection
      id="connections-models"
      title={connectionCategoryTitles.models}
      description={getHost().kind === 'web' ? messages().connections.studioModelsDescription(getCredentialStoreName()) : messages().connections.theModelsYourAgentsThinkWith(getCredentialStoreName())}
    >
      {loadError && <ConnectionsNotice tone="danger">{messages().connections.couldNotLoadAiModels}{' '}{describeError(loadError)}</ConnectionsNotice>}
      {!loadError && !connections && <ConnectionsNotice>{messages().connections.loadingAiModels}</ConnectionsNotice>}
      {connections && countConnectedModels(connections) === 0 && <NoModelYet hasLocalCli={localCliConnections.some((connection) => connection.localCli?.installed)} />}
      <LowCreditBanner balance={creditBalanceState.data} />
      {defaultModel && <DefaultModelClosingNotice key={`${defaultModel.provider}:${defaultModel.name}`} place="connections" onSwitched={() => void onKeysChanged()} />}
      {connections?.some((connection) => connection.provider === 'graphrt' && connection.state !== 'available') && (
        <p className="m-0 text-[13px] leading-normal text-muted">{messages().graphrtCredit.chooseHint}</p>
      )}
      {connections && (
        <div id={recommendedTargetIds.keyedCards} className={connectionCardGridClassNames}>
          {keyedConnections.map(renderCard)}
        </div>
      )}
      {localCliConnections.length > 0 && (
        <div id={recommendedTargetIds.localCli} role="group" aria-labelledby="connections-local-cli-h" className="flex min-w-0 flex-col gap-3 pt-2">
          <div className="flex flex-col gap-0.5">
            <h3 id="connections-local-cli-h" className="m-0 text-[14px] font-semibold">
              {messages().connections.alreadySignedInOnThisComputer}
            </h3>
            <p className="m-0 text-[13px] leading-normal text-muted">
              {messages().connections.experimentalGraphrtCanThinkWithYour}
            </p>
          </div>
          <div className="grid grid-cols-[repeat(auto-fill,minmax(min(100%,360px),1fr))] gap-3">{localCliConnections.map(renderLocalCliCard)}</div>
        </div>
      )}
      <MoreLocalCliSection connections={moreLocalCliConnections} renderCard={renderLocalCliCard} />
      {renderSetupDialog()}
      {removeErrorMessage && (
        <p aria-live="polite" className="m-0 text-[13px] text-danger">
          {removeErrorMessage}
        </p>
      )}
    </ConnectionsSection>
  )
}
