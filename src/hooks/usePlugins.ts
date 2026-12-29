import { useCallback, useMemo, useRef, useState } from 'react'
import {
  deletePluginConfig,
  installPlugin,
  installPluginBrowser,
  installPluginRuntime,
  installPluginVersion,
  listInstalledPlugins,
  listPluginCatalog,
  listenToBrowserRuntimeEvents,
  listenToPluginEvents,
  removePlugin,
  setPluginConfig,
  setPluginTrusted,
  updatePlugin,
} from '@/api/plugins'
import type { BrowserRuntimeEvent, InstalledPlugin, PluginCatalog, PluginEvent, PluginInstallStage, PluginPermissions } from '@/api/pluginTypes'
import { BackendError, isBackendErrorWithCode, type PluginAsksForMoreDetails } from '@/api/client'
import { describeError } from '@/lib/agentDisplay'
import { findPluginDisplayName } from '@/lib/pluginDisplayName'
import { describeBrowserRuntimeEvent } from './useBrowserRuntime'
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
  /**
   * Also download the Chromium the plugin needs (a plugin whose catalog entry says `needs_browser`), after the
   * runtime. Pass true only when the screen said so (see `browserInstallNote`).
   */
  withBrowser?: boolean
}

/** Tells the screen when the Chromium download of a plugin starts and ends, so events of it can be shown as its progress. */
interface BrowserDownloadWatch {
  started: (name: string) => void
  ended: (name: string) => void
}

/**
 * Installs a plugin, then the plugin runtime and the browser when the approval included them. A failed
 * download keeps the plugin installed and says so (and what to do: the plugin page offers it again).
 */
async function installPluginWithRuntime(
  name: string,
  approvedPermissions: PluginPermissions,
  options: PluginInstallOptions | undefined,
  browserWatch: BrowserDownloadWatch,
): Promise<void> {
  await installPlugin(name, approvedPermissions)
  if (options?.withPluginRuntime) {
    try {
      await installPluginRuntime()
    } catch (runtimeError) {
      throw new Error(messages().plugins.runtimeDownloadFailed(describeError(runtimeError)))
    }
  }
  if (!options?.withBrowser) return
  browserWatch.started(name)
  try {
    await installPluginBrowser(name)
  } catch (browserError) {
    throw new Error(messages().plugins.browserDownloadFailed(describeError(browserError)))
  } finally {
    browserWatch.ended(name)
  }
}

/** What an approval brings in: a plugin installed with Install, an update, or a version picked from the Versions list. */
export type PluginApprovalKind = 'install' | 'update' | 'version'

/**
 * An install waiting for the person's yes: the backend refused it because the verified package asks for more than
 * was approved, or (Versions list) only looked at the package. Nothing was installed. The dialog shows what the
 * package asks for and installs it with exactly that.
 */
export interface PendingPermissionApproval {
  kind: PluginApprovalKind
  /** The version the package is. */
  version: string
  /** Everything the package asks for; approving installs it with exactly this. */
  requested: PluginPermissions
  /** What the installed version asks for, to mark what is new; null when it is not installed. */
  installed: PluginPermissions | null
  /** The installed version, for "Use v0.1.0 instead of v1.0.0?"; null when it is not installed. */
  installedVersion: string | null
  /** The yes is being installed. */
  isBusy: boolean
  /** Why the install after the yes failed; the dialog stays open and says so. */
  error: string | null
}

/** How a version from the Versions list went: installed, the person said no, or it failed before any question. */
export type PluginVersionInstallOutcome = { status: 'installed' } | { status: 'cancelled' } | { status: 'failed'; error: unknown }

/** How to try again with the full list, when the package asks for more than was approved. */
interface ApprovalRetry {
  kind: PluginApprovalKind
  retry: (approved: PluginPermissions) => Promise<unknown>
}

/** How a question ended: installed (with what went wrong after, e.g. the runtime download), or the person said no. */
type ApprovalEnd = { status: 'done'; message: string | null } | { status: 'cancelled' }

interface PendingApprovalWithRetry extends PendingPermissionApproval {
  retry: (approved: PluginPermissions) => Promise<unknown>
  settle: (end: ApprovalEnd) => void
}

type OperationOutcome = { status: 'done'; message: string | null } | { status: 'cancelled'; message: string } | { status: 'failed'; error: unknown; message: string }

const operationForApproval: Readonly<Record<PluginApprovalKind, PluginOperation>> = { install: 'installing', update: 'updating', version: 'installing' }

/** A failed install / update / remove / trust: "Could not install X" and the error behind it. */
export interface PluginOperationFailure {
  title: string
  error: unknown
}

export interface PluginsState extends AsyncDataState<PluginInventory> {
  progressByName: Record<string, PluginInstallProgress>
  /** While a plugin's Chromium downloads: the line to show ("Downloading Chromium · 40%"), else absent. */
  browserProgressByName: Record<string, string>
  operationByName: Record<string, PluginOperation>
  /** Last failed install / update / remove / trust per plugin, as text to show. */
  errorByName: Record<string, string>
  /** The same failures with what they rejected with, to explain a known error kind. */
  failureByName: Record<string, PluginOperationFailure>
  /**
   * Installs with what the screen showed as the limit: a plugin asking for more is refused. Resolves with the
   * text of what went wrong (the same as `errorByName`), or null when everything asked for was done; the plugin
   * can be installed even then (its runtime or browser did not download).
   */
  install: (name: string, approvedPermissions: PluginPermissions, options?: PluginInstallOptions) => Promise<string | null>
  /** Updates; an update that asks for more needs the permissions the person approved. */
  update: (name: string, approvedPermissions?: PluginPermissions) => Promise<void>
  /**
   * Installs one version from the Versions list. The first call only looks (the backend downloads and checks the
   * package and installs nothing), then the question waits in `approvalByName`; it resolves once the person has
   * answered and the install is done. Errors before the question are returned, not put in `errorByName`.
   */
  installVersion: (name: string, version: string) => Promise<PluginVersionInstallOutcome>
  /** Installs waiting for the person's yes, per plugin (see {@link PendingPermissionApproval}). */
  approvalByName: Record<string, PendingPermissionApproval>
  /** Installs a waiting one with everything its package asks for (what the dialog showed); the dialog stays open meanwhile. */
  approvePermissions: (name: string) => Promise<void>
  /** Drops a waiting one: nothing is installed. */
  cancelApproval: (name: string) => void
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

/** Follows the Chromium download of the plugin being installed (`node-runtime-event`), as a line per plugin. */
function useBrowserDownloadProgress() {
  const [browserProgressByName, setBrowserProgressByName] = useState<Record<string, string>>({})
  const downloading = useRef<string | null>(null)
  const handleEvent = useCallback((runtimeEvent: BrowserRuntimeEvent) => {
    const name = downloading.current
    const line = describeBrowserRuntimeEvent(runtimeEvent)
    if (name && line) setBrowserProgressByName((previous) => ({ ...previous, [name]: line }))
  }, [])
  useBackendSubscription(listenToBrowserRuntimeEvents, handleEvent)
  const watch = useMemo<BrowserDownloadWatch>(
    () => ({
      started: (name) => {
        downloading.current = name
        setBrowserProgressByName((previous) => ({ ...previous, [name]: messages().plugins.downloadingBrowser }))
      },
      ended: (name) => {
        downloading.current = null
        setBrowserProgressByName((previous) => withoutKey(previous, name))
      },
    }),
    [],
  )
  return { browserProgressByName, watch }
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
  const { browserProgressByName, watch: browserWatch } = useBrowserDownloadProgress()
  const { saveConfig, clearConfig } = usePluginConfigActions(reload)
  const [operationByName, setOperationByName] = useState<Record<string, PluginOperation>>({})
  const [errorByName, setErrorByName] = useState<Record<string, string>>({})
  const [failureByName, setFailureByName] = useState<Record<string, PluginOperationFailure>>({})
  const [approvalByName, setApprovalByName] = useState<Record<string, PendingApprovalWithRetry>>({})

  const runOperation = useCallback(
    async (name: string, operation: PluginOperation, work: () => Promise<unknown>, approval?: ApprovalRetry, showsError = true): Promise<OperationOutcome> => {
      setOperationByName((previous) => ({ ...previous, [name]: operation }))
      setErrorByName((previous) => withoutKey(previous, name))
      setFailureByName((previous) => withoutKey(previous, name))
      const pluginLabel = findInventoryDisplayName(inventory, name)
      let refusal: PluginAsksForMoreDetails | null = null
      try {
        await work()
        await reload()
        return { status: 'done', message: null }
      } catch (operationError) {
        const message = messages().plugins.couldNotOperate(operationVerbs[operation], pluginLabel, describeError(operationError))
        if (approval && isBackendErrorWithCode(operationError, 'plugin_asks_for_more') && operationError.details) {
          refusal = operationError.details
        } else {
          if (showsError) {
            setErrorByName((previous) => ({ ...previous, [name]: message }))
            setFailureByName((previous) => ({ ...previous, [name]: { title: messages().errorHelp.operationFailed(operationVerbs[operation], pluginLabel), error: operationError } }))
          }
          return { status: 'failed', error: operationError, message }
        }
      } finally {
        setOperationByName((previous) => withoutKey(previous, name))
        clearProgress(name)
      }
      // Nothing was installed: show everything the package asks for, and wait for the person's answer.
      const { version, requested } = refusal
      const installedPlugin = findInstalledPlugin(inventory, name)
      const end = await new Promise<ApprovalEnd>((settle) => {
        const pending: PendingApprovalWithRetry = {
          kind: approval.kind,
          version,
          requested,
          installed: installedPlugin?.permissions ?? null,
          installedVersion: installedPlugin?.version ?? null,
          isBusy: false,
          error: null,
          retry: approval.retry,
          settle,
        }
        setApprovalByName((previous) => ({ ...previous, [name]: pending }))
      })
      if (end.status === 'done') return { status: 'done', message: end.message }
      return { status: 'cancelled', message: messages().plugins.errorAsksForMore(version) }
    },
    [reload, clearProgress, inventory],
  )

  const changeApproval = useCallback(
    (name: string, change: Partial<PendingApprovalWithRetry>) =>
      setApprovalByName((previous) => {
        const pending = previous[name]
        return pending ? { ...previous, [name]: { ...pending, ...change } } : previous
      }),
    [],
  )

  const approvePermissions = useCallback(
    async (name: string) => {
      const pending = approvalByName[name]
      if (!pending || pending.isBusy) return
      changeApproval(name, { isBusy: true, error: null })
      setOperationByName((previous) => ({ ...previous, [name]: operationForApproval[pending.kind] }))
      let end: ApprovalEnd | null = null
      try {
        // Exactly what the dialog showed. A package asking for more than that is refused again.
        await pending.retry(pending.requested)
        end = { status: 'done', message: null }
      } catch (approveError) {
        if (isBackendErrorWithCode(approveError, 'plugin_asks_for_more') && approveError.details) {
          // The package changed since the question: ask again with what it asks for now.
          changeApproval(name, { isBusy: false, version: approveError.details.version, requested: approveError.details.requested })
        } else if (approveError instanceof BackendError) {
          changeApproval(name, { isBusy: false, error: describeError(approveError) })
        } else {
          // The plugin is installed, but what came after (its runtime or browser download) failed.
          const message = describeError(approveError)
          setErrorByName((previous) => ({ ...previous, [name]: message }))
          end = { status: 'done', message }
        }
      } finally {
        setOperationByName((previous) => withoutKey(previous, name))
        clearProgress(name)
      }
      if (!end) return
      await reload()
      setApprovalByName((previous) => withoutKey(previous, name))
      pending.settle(end)
    },
    [approvalByName, changeApproval, clearProgress, reload],
  )

  const cancelApproval = useCallback(
    (name: string) => {
      const pending = approvalByName[name]
      if (!pending || pending.isBusy) return
      setApprovalByName((previous) => withoutKey(previous, name))
      pending.settle({ status: 'cancelled' })
    },
    [approvalByName],
  )

  return {
    ...inventoryState,
    progressByName,
    browserProgressByName,
    operationByName,
    errorByName,
    failureByName,
    approvalByName,
    install: async (name, approvedPermissions, options) => {
      const retry = (approved: PluginPermissions) => installPluginWithRuntime(name, approved, options, browserWatch)
      const outcome = await runOperation(name, 'installing', () => retry(approvedPermissions), { kind: 'install', retry })
      return outcome.message
    },
    update: async (name, approvedPermissions) => {
      const retry = (approved: PluginPermissions) => updatePlugin(name, approved)
      await runOperation(name, 'updating', () => updatePlugin(name, approvedPermissions ?? null), { kind: 'update', retry })
    },
    installVersion: async (name, version) => {
      const retry = (approved: PluginPermissions) => installPluginVersion(name, version, approved)
      // Without permissions the backend only looks at the package, so the person is always asked first.
      const outcome = await runOperation(name, 'installing', () => installPluginVersion(name, version, null), { kind: 'version', retry }, false)
      if (outcome.status === 'failed') return { status: 'failed', error: outcome.error }
      return outcome.status === 'done' ? { status: 'installed' } : { status: 'cancelled' }
    },
    approvePermissions,
    cancelApproval,
    remove: async (name) => {
      await runOperation(name, 'removing', () => removePlugin(name))
    },
    setTrusted: async (name, trusted, approvedPermissions) => {
      await runOperation(name, 'trusting', () => setPluginTrusted(name, trusted, approvedPermissions))
    },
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
