import { useCallback, useState } from 'react'
import {
  deletePluginConfig,
  installPlugin,
  installPluginRuntime,
  listInstalledPlugins,
  listPluginCatalog,
  listenToPluginEvents,
  removePlugin,
  setPluginConfig,
  setPluginTrusted,
  updatePlugin,
} from '@/api/plugins'
import type { InstalledPlugin, PluginCatalog, PluginEvent, PluginInstallStage, PluginPermissions } from '@/api/pluginTypes'
import { describeError } from '@/lib/agentDisplay'
import { findPluginDisplayName } from '@/lib/pluginDisplayName'
import { useAsyncData, type AsyncDataState } from './useAsyncData'
import { useBackendSubscription } from './useBackendSubscription'
import { toError } from '@/lib/errors'
import { messages } from '@/i18n'
import { localizedRecord } from '@/i18n/localized'

/** Installed plugins plus the catalog. The catalog may fail on its own (offline) without hiding installed plugins. */
export interface PluginInventory {
  catalog: PluginCatalog | null
  catalogError: Error | null
  installed: InstalledPlugin[]
}

/** The latest `install_progress` of a plugin being installed or updated. */
export interface PluginInstallProgress {
  stage: PluginInstallStage
  /** 0 to 100 when the download size is known, else null. */
  percent: number | null
  message: string | null
}

export type PluginOperation = 'installing' | 'updating' | 'removing' | 'trusting'

const operationVerbs: Readonly<Record<PluginOperation, string>> = localizedRecord(() => messages().plugins.operations)

/** Extra work the same install click approved. */
export interface PluginInstallOptions {
  /**
   * Also download the plugin runtime (Node.js) once the plugin is installed. Pass true only
   * when the approval on screen said so (see `pluginRuntimeInstallNote`).
   */
  withPluginRuntime?: boolean
}

/**
 * Installs a plugin, then the plugin runtime when the approval included it. A failed runtime
 * download keeps the plugin installed and says so.
 */
async function installPluginWithRuntime(name: string, approvedPermissions: PluginPermissions, options: PluginInstallOptions | undefined): Promise<void> {
  await installPlugin(name, approvedPermissions)
  if (!options?.withPluginRuntime) return
  try {
    await installPluginRuntime()
  } catch (runtimeError) {
    throw new Error(messages().plugins.runtimeDownloadFailed(describeError(runtimeError)))
  }
}

/** A failed install / update / remove / trust: "Could not install X" and the error behind it. */
export interface PluginOperationFailure {
  title: string
  error: unknown
}

export interface PluginsState extends AsyncDataState<PluginInventory> {
  progressByName: Record<string, PluginInstallProgress>
  operationByName: Record<string, PluginOperation>
  /** Last failed install / update / remove / trust per plugin, as text to show. */
  errorByName: Record<string, string>
  /** The same failures with what they rejected with, to explain a known error kind. */
  failureByName: Record<string, PluginOperationFailure>
  /** Installs with what the screen showed as the limit: a plugin asking for more is refused. */
  install: (name: string, approvedPermissions: PluginPermissions, options?: PluginInstallOptions) => Promise<void>
  /** Updates; an update that asks for more needs the permissions the person approved. */
  update: (name: string, approvedPermissions?: PluginPermissions) => Promise<void>
  remove: (name: string) => Promise<void>
  /** Trusting needs the permissions shown next to the toggle; the backend refuses a plugin asking for more. */
  setTrusted: (name: string, trusted: boolean, approvedPermissions: PluginPermissions | null) => Promise<void>
  /** Saves a setting; rejects with the backend error so the form can show it. */
  saveConfig: (name: string, variable: string, value: string) => Promise<void>
  /** Clears a setting; rejects with the backend error so the form can show it. */
  clearConfig: (name: string, variable: string) => Promise<void>
}

async function loadPluginInventory(): Promise<PluginInventory> {
  const [installed, catalogResult] = await Promise.all([
    listInstalledPlugins(),
    listPluginCatalog(false).then(
      (catalog) => ({ catalog, catalogError: null }),
      (catalogError: unknown) => ({ catalog: null, catalogError: toError(catalogError) }),
    ),
  ])
  return { installed, ...catalogResult }
}

/** Turns an `install_progress` event into the progress shown next to a plugin (percent when the size is known). */
export function toInstallProgress(pluginEvent: Extract<PluginEvent, { type: 'install_progress' }>): PluginInstallProgress {
  const { receivedBytes, totalBytes } = pluginEvent
  const percent = receivedBytes !== null && totalBytes ? Math.min(100, Math.round((receivedBytes / totalBytes) * 100)) : null
  return { stage: pluginEvent.stage, percent, message: pluginEvent.message }
}

function withoutKey<Value>(record: Record<string, Value>, key: string): Record<string, Value> {
  const remaining = { ...record }
  delete remaining[key]
  return remaining
}

/** Follows `plugin-event`: keeps install progress per plugin and reloads when plugins change. */
function usePluginInstallProgress(reload: () => Promise<void>) {
  const [progressByName, setProgressByName] = useState<Record<string, PluginInstallProgress>>({})
  const handlePluginEvent = useCallback(
    (pluginEvent: PluginEvent) => {
      if (pluginEvent.type === 'install_progress') {
        setProgressByName((previous) => ({ ...previous, [pluginEvent.name]: toInstallProgress(pluginEvent) }))
        return
      }
      void reload()
    },
    [reload],
  )
  useBackendSubscription(listenToPluginEvents, handlePluginEvent)
  const clearProgress = useCallback((name: string) => setProgressByName((previous) => withoutKey(previous, name)), [])
  return { progressByName, clearProgress }
}

/** Saving and clearing settings: errors reach the caller (the inline form shows them). */
function usePluginConfigActions(reload: () => Promise<void>) {
  const saveConfig = useCallback(
    async (name: string, variable: string, value: string) => {
      await setPluginConfig(name, variable, value)
      await reload()
    },
    [reload],
  )
  const clearConfig = useCallback(
    async (name: string, variable: string) => {
      await deletePluginConfig(name, variable)
      await reload()
    },
    [reload],
  )
  return { saveConfig, clearConfig }
}

/**
 * Installed plugins and the catalog (Connections → Plugins, screen 05), with install
 * progress from `plugin-event` and the actions that change them. Each action reloads the
 * list afterwards; a failed install / update / remove / trust lands in `errorByName`.
 *
 * @returns Inventory data, per-plugin progress, operation and error, and the actions (PluginsState)
 */
export function usePlugins(): PluginsState {
  const inventoryState = useAsyncData(loadPluginInventory, [])
  const { reload, data: inventory } = inventoryState
  const { progressByName, clearProgress } = usePluginInstallProgress(reload)
  const { saveConfig, clearConfig } = usePluginConfigActions(reload)
  const [operationByName, setOperationByName] = useState<Record<string, PluginOperation>>({})
  const [errorByName, setErrorByName] = useState<Record<string, string>>({})
  const [failureByName, setFailureByName] = useState<Record<string, PluginOperationFailure>>({})

  const runOperation = useCallback(
    async (name: string, operation: PluginOperation, work: () => Promise<unknown>) => {
      setOperationByName((previous) => ({ ...previous, [name]: operation }))
      setErrorByName((previous) => withoutKey(previous, name))
      setFailureByName((previous) => withoutKey(previous, name))
      try {
        await work()
        await reload()
      } catch (operationError) {
        const pluginLabel = findInventoryDisplayName(inventory, name)
        setErrorByName((previous) => ({ ...previous, [name]: messages().plugins.couldNotOperate(operationVerbs[operation], pluginLabel, describeError(operationError)) }))
        setFailureByName((previous) => ({ ...previous, [name]: { title: messages().errorHelp.operationFailed(operationVerbs[operation], pluginLabel), error: operationError } }))
      } finally {
        setOperationByName((previous) => withoutKey(previous, name))
        clearProgress(name)
      }
    },
    [reload, clearProgress, inventory],
  )

  return {
    ...inventoryState,
    progressByName,
    operationByName,
    errorByName,
    failureByName,
    install: (name, approvedPermissions, options) => runOperation(name, 'installing', () => installPluginWithRuntime(name, approvedPermissions, options)),
    update: (name, approvedPermissions) => runOperation(name, 'updating', () => updatePlugin(name, approvedPermissions ?? null)),
    remove: (name) => runOperation(name, 'removing', () => removePlugin(name)),
    setTrusted: (name, trusted, approvedPermissions) => runOperation(name, 'trusting', () => setPluginTrusted(name, trusted, approvedPermissions)),
    saveConfig,
    clearConfig,
  }
}

/**
 * The display name of the plugin named `name`: from the installed copy, else the catalog,
 * else the humanized name (also while loading).
 *
 * @param inventory - From {@link usePlugins}, or null while loading (PluginInventory | null)
 * @param name - Technical plugin name (string)
 * @returns The name to show people (string)
 */
export function findInventoryDisplayName(inventory: PluginInventory | null, name: string): string {
  return findPluginDisplayName([...(inventory?.installed ?? []), ...(inventory?.catalog?.plugins ?? [])], name)
}

/** The installed plugin with this name, or null (also while loading). */
export function findInstalledPlugin(inventory: PluginInventory | null, name: string): InstalledPlugin | null {
  return inventory?.installed.find((installedPlugin) => installedPlugin.name === name) ?? null
}
