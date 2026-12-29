import { useState } from 'react'
import type { PluginPermissions } from '@/api/pluginTypes'
import { ConfirmChangeDialog } from '@/components/ConfirmChangeDialog'
import { ErrorHelpNotice } from '@/components/errors/ErrorHelpNotice'
import { Button, type ButtonSize } from '@/components/ui'
import { findInventoryDisplayName, type PendingPermissionApproval, type PluginsState } from '@/hooks/usePlugins'
import { describeError } from '@/lib/agentDisplay'
import { explainBackendError } from '@/lib/errorHelp'
import { hasPermissions, permissionChanges } from '@/lib/pluginPermissions'
import { describeDeclaredAccess, describeInstallProgress, type PluginListItem } from './pluginDisplay'
import { useT } from '@/i18n'

interface PluginActionProps {
  item: PluginListItem
  plugins: PluginsState
  size?: ButtonSize
  /** `id` of the note that says why the button is disabled (see `PluginNewerAppNotice`). */
  describedBy?: string
}

/**
 * The plugin cannot be installed now: it needs a newer app (nothing installs until the app is updated),
 * or it only runs in the desktop app and this is Graphrt Studio.
 */
function waitsForNewerApp(item: PluginListItem): boolean {
  return Boolean(item.needsNewerApp) || Boolean(item.desktopOnlyHere)
}

function isBusy(item: PluginListItem, plugins: PluginsState): boolean {
  return plugins.operationByName[item.name] !== undefined
}

interface PluginInstallButtonProps extends PluginActionProps {
  ariaLabel?: string
  /** The approval next to the button says the plugin runtime downloads too (see `pluginRuntimeInstallNote`). */
  withPluginRuntime?: boolean
  /** The note next to the button says the plugin's browser (Chromium) downloads too (see `browserInstallNote`). */
  withBrowser?: boolean
}

/**
 * Installs right away: render it only where what the plugin asks for is on screen next
 * to it (the detail page, or the card's approval step), so the click is an informed OK.
 */
export function PluginInstallButton({ item, plugins, size = 'sm', ariaLabel, withPluginRuntime = false, withBrowser = false, describedBy }: PluginInstallButtonProps) {
  const t = useT().plugins
  const isInstalling = plugins.operationByName[item.name] === 'installing'
  return (
    <Button
      size={size}
      aria-label={ariaLabel ?? t.installPlugin(item.displayName)}
      aria-describedby={describedBy}
      disabled={isBusy(item, plugins) || waitsForNewerApp(item)}
      onClick={() => void plugins.install(item.name, item.permissions, { withPluginRuntime, withBrowser })}
    >
      {isInstalling ? t.installing : t.install}
    </Button>
  )
}

/** The permissions of one side of an update, in the words of the plugin page. */
function PermissionLines({ permissions }: { permissions: PluginPermissions }) {
  const t = useT().plugins
  const lines = [...(permissions.secrets ? [t.receivesSecrets] : []), ...(permissions.env.length > 0 ? [t.readsSettingsList(permissions.env.join(', '))] : []), ...describeDeclaredAccess(permissions)]
  return (
    <ul className="m-0 flex list-disc flex-col gap-1 pl-5">
      {lines.map((line) => (
        <li key={line}>{line}</li>
      ))}
    </ul>
  )
}

interface PermissionApprovalDialogProps {
  title: string
  intro: string
  /** What is new compared to the installed version (null for a plugin that is not installed). */
  added: PluginPermissions | null
  /** What the installed version asked for and this one no longer does. */
  removed: PluginPermissions | null
  /** Everything it asks for, for a plugin that is not installed yet. */
  everything: PluginPermissions | null
  trustNote: string | null
  confirmLabel: string
  onApprove: () => void
  onCancel: () => void
  isBusy: boolean
}

/**
 * The question before a plugin gets more than it has: what is new (and what is dropped), or everything a plugin
 * that is not installed asks for, in plain words, and a button that approves exactly that.
 */
function PermissionApprovalDialog({ title, intro, added, removed, everything, trustNote, confirmLabel, onApprove, onCancel, isBusy: busy }: PermissionApprovalDialogProps) {
  const t = useT().plugins
  return (
    <ConfirmChangeDialog title={title} confirmLabel={confirmLabel} cancelLabel={t.approveUpdateCancel} onConfirm={onApprove} onCancel={onCancel} isBusy={busy}>
      <p className="m-0">{intro}</p>
      {everything && (
        <div className="flex flex-col gap-1">
          <span className="font-medium text-ink">{t.approveEverything}</span>
          <PermissionLines permissions={everything} />
        </div>
      )}
      {added && (
        <div className="flex flex-col gap-1">
          <span className="font-medium text-ink">{t.approveUpdateNew}</span>
          <PermissionLines permissions={added} />
        </div>
      )}
      {removed && describeDeclaredAccess(removed).length + removed.env.length > 0 && (
        <div className="flex flex-col gap-1">
          <span className="font-medium text-ink">{t.approveUpdateDropped}</span>
          <PermissionLines permissions={removed} />
        </div>
      )}
      {trustNote && <p className="m-0 text-[13px] text-muted">{trustNote}</p>}
    </ConfirmChangeDialog>
  )
}

/**
 * The question before an update that asks for more: what is new (and what is dropped) in plain
 * words, and a button that approves exactly that (graphrt's `--approve-permissions`).
 */
function ApproveUpdateDialog({ item, onApprove, onCancel, isBusy: busy }: { item: PluginListItem; onApprove: () => void; onCancel: () => void; isBusy: boolean }) {
  const t = useT().plugins
  return (
    <PermissionApprovalDialog
      title={t.approveUpdateTitle(item.displayName)}
      intro={t.approveUpdateIntro(item.displayName, item.version)}
      added={item.permissionChanges?.added ?? null}
      removed={item.permissionChanges?.removed ?? null}
      everything={null}
      trustNote={t.approveUpdateTrust}
      confirmLabel={t.approveUpdateButton}
      onApprove={onApprove}
      onCancel={onCancel}
      isBusy={busy}
    />
  )
}

/**
 * The question after the backend refused an install because the verified package asks for more than was approved
 * (a version from the Versions list, or a catalog entry that listed less than its package): everything the package
 * asks for, with what is new marked. Nothing is installed unless the person says yes, and then exactly this list.
 */
function PendingApprovalDialog({ name, pending, plugins }: { name: string; pending: PendingPermissionApproval; plugins: PluginsState }) {
  const t = useT().plugins
  const displayName = findInventoryDisplayName(plugins.data, name)
  const { kind, version, requested, installed } = pending
  const changes = installed ? permissionChanges(requested, installed) : null
  const intro = kind !== 'version' ? t.approvePackageIntro(displayName, version) : installed ? t.approveVersionIntro(displayName, version) : t.approveFirstInstallIntro(displayName, version)
  return (
    <PermissionApprovalDialog
      title={t.approveUpdateTitle(displayName)}
      intro={intro}
      added={changes && hasPermissions(changes.added) ? changes.added : null}
      removed={changes?.removed ?? null}
      everything={installed ? null : requested}
      trustNote={installed ? (kind === 'update' ? t.approveUpdateTrust : t.approveVersionTrust) : null}
      confirmLabel={kind === 'update' ? t.approveUpdateButton : t.approveInstallButton}
      onApprove={() => void plugins.approvePermissions(name)}
      onCancel={() => plugins.cancelApproval(name)}
      isBusy={plugins.operationByName[name] !== undefined}
    />
  )
}

export function PluginUpdateButton({ item, plugins, size = 'sm', describedBy }: PluginActionProps) {
  const t = useT().plugins
  const [isAsking, setIsAsking] = useState(false)
  const isUpdating = plugins.operationByName[item.name] === 'updating'
  // An update that asks for more waits for a yes that shows what is new.
  const needsApproval = item.updateNeedsApproval && item.permissionChanges
  return (
    <>
      <Button
        size={size}
        aria-label={t.updatePlugin(item.displayName)}
        aria-describedby={describedBy}
        disabled={isBusy(item, plugins) || waitsForNewerApp(item)}
        onClick={() => (needsApproval ? setIsAsking(true) : void plugins.update(item.name))}
      >
        {isUpdating ? t.updating : t.updateTo(item.version)}
      </Button>
      {isAsking && (
        <ApproveUpdateDialog
          item={item}
          isBusy={isUpdating}
          onCancel={() => setIsAsking(false)}
          onApprove={() => {
            setIsAsking(false)
            void plugins.update(item.name, item.permissions)
          }}
        />
      )}
    </>
  )
}

export function PluginRemoveButton({ item, plugins, size = 'sm' }: PluginActionProps) {
  const t = useT().plugins
  const isRemoving = plugins.operationByName[item.name] === 'removing'
  return (
    <Button variant="danger" size={size} aria-label={t.removePlugin(item.displayName)} disabled={isBusy(item, plugins)} onClick={() => void plugins.remove(item.name)}>
      {isRemoving ? t.removing : t.remove}
    </Button>
  )
}

/** Live install / update progress and the last failed action of one plugin. Nothing when idle. */
export function PluginOperationFeedback({ pluginName, plugins }: { pluginName: string; plugins: PluginsState }) {
  const progress = plugins.progressByName[pluginName]
  const browserProgress = plugins.browserProgressByName[pluginName]
  const errorMessage = plugins.errorByName[pluginName]
  const failure = plugins.failureByName[pluginName]
  const pending = plugins.approvalByName[pluginName]
  const help = failure ? explainBackendError(failure.error) : null
  if (!progress && !browserProgress && !errorMessage && !pending) return null
  return (
    <div className="flex flex-col gap-1">
      {pending && <PendingApprovalDialog name={pluginName} pending={pending} plugins={plugins} />}
      {browserProgress ? (
        <span role="status" className="text-[13px] text-ink-2">
          {browserProgress}
        </span>
      ) : (
        progress && (
          <span role="status" className="text-[13px] text-ink-2">
            {describeInstallProgress(progress)}
          </span>
        )
      )}
      {failure && help ? (
        <ErrorHelpNotice help={help} title={failure.title} detail={describeError(failure.error)} pluginName={pluginName} hidesRemedy />
      ) : (
        errorMessage && (
          <p role="alert" className="m-0 text-[13px] leading-normal text-danger">
            {errorMessage}
          </p>
        )
      )}
    </div>
  )
}
