import { useState } from 'react'
import type { PluginPermissions } from '@/api/pluginTypes'
import { ConfirmChangeDialog } from '@/components/ConfirmChangeDialog'
import { ErrorHelpNotice } from '@/components/errors/ErrorHelpNotice'
import { Button, type ButtonSize } from '@/components/ui'
import { findInventoryDisplayName, type PendingPermissionApproval, type PluginsState } from '@/hooks/usePlugins'
import { describeError } from '@/lib/agentDisplay'
import { explainBackendError } from '@/lib/errorHelp'
import { permissionsAddedOver } from '@/lib/pluginPermissions'
import { describeDeclaredAccess, describeInstallProgress, describePluginPermissions, type PluginListItem } from './pluginDisplay'
import { messages, useT } from '@/i18n'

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

/** Lines as a bullet list, in the words of the plugin page. */
function LineList({ lines }: { lines: string[] }) {
  return (
    <ul className="m-0 flex list-disc flex-col gap-1 pl-5">
      {lines.map((line) => (
        <li key={line}>{line}</li>
      ))}
    </ul>
  )
}

/** One side of an update (what is new, what is dropped), in the words of the plugin page. */
function changeLines(permissions: PluginPermissions, network: boolean): string[] {
  const t = messages().plugins
  return [...(network ? [t.connectsInternet] : []), ...(permissions.secrets ? [t.receivesSecrets] : []), ...(permissions.env.length > 0 ? [t.readsSettingsList(permissions.env.join(', '))] : []), ...describeDeclaredAccess(permissions)]
}

interface PermissionApprovalDialogProps {
  title: string
  intro: string
  /** What is new compared to the installed version, as lines; empty when nothing is new or it is not installed. */
  added: string[]
  /** What the installed version asked for and this one no longer does, as lines. */
  removed: string[]
  /** Everything it asks for, as lines; empty only for a short question that adds nothing. */
  everything: string[]
  notes: string[]
  confirmLabel: string
  onApprove: () => void
  onCancel: () => void
  isBusy: boolean
  /** Why the install after the yes failed (the dialog stays open). */
  error?: string | null
}

/**
 * The question before a plugin gets something: what is new and what is dropped, then everything it asks for, in
 * plain words, and a button that approves exactly that.
 */
function PermissionApprovalDialog({ title, intro, added, removed, everything, notes, confirmLabel, onApprove, onCancel, isBusy: busy, error = null }: PermissionApprovalDialogProps) {
  const t = useT().plugins
  return (
    <ConfirmChangeDialog title={title} confirmLabel={busy ? t.installingVersion : confirmLabel} cancelLabel={t.approveUpdateCancel} onConfirm={onApprove} onCancel={onCancel} isBusy={busy}>
      <p className="m-0">{intro}</p>
      {added.length > 0 && (
        <div className="flex flex-col gap-1">
          <span className="font-medium text-ink">{t.approveUpdateNew}</span>
          <LineList lines={added} />
        </div>
      )}
      {everything.length > 0 && (
        <div className="flex flex-col gap-1">
          <span className="font-medium text-ink">{t.approveEverything}</span>
          <LineList lines={everything} />
        </div>
      )}
      {removed.length > 0 && (
        <div className="flex flex-col gap-1">
          <span className="font-medium text-ink">{t.approveUpdateDropped}</span>
          <LineList lines={removed} />
        </div>
      )}
      {notes.map((note) => (
        <p key={note} className="m-0 text-[13px] text-muted">
          {note}
        </p>
      ))}
      {error && (
        <p role="alert" className="m-0 text-[13px] text-danger">
          {t.versionInstallFailed(error)}
        </p>
      )}
    </ConfirmChangeDialog>
  )
}

/** What is new and what is dropped from `installed` to `requested`, as lines (internet access included). */
function describeChanges(requested: PluginPermissions, installed: PluginPermissions): { added: string[]; removed: string[] } {
  return {
    added: changeLines(permissionsAddedOver(requested, installed), requested.network && !installed.network),
    removed: changeLines(permissionsAddedOver(installed, requested), installed.network && !requested.network),
  }
}

/**
 * The question before an update that asks for more: what is new (and what is dropped) in plain
 * words, then everything it asks for, and a button that approves exactly that (graphrt's `--approve-permissions`).
 */
function ApproveUpdateDialog({ item, onApprove, onCancel, isBusy: busy }: { item: PluginListItem; onApprove: () => void; onCancel: () => void; isBusy: boolean }) {
  const t = useT().plugins
  const added = item.permissionChanges ? changeLines(item.permissionChanges.added, false) : []
  const removed = item.permissionChanges ? changeLines(item.permissionChanges.removed, false) : []
  return (
    <PermissionApprovalDialog
      title={t.approveUpdateTitle(item.displayName)}
      intro={t.approveUpdateIntro(item.displayName, item.version)}
      added={added}
      removed={removed}
      everything={describePluginPermissions(item.permissions, item.needsBrowser)}
      notes={[t.approveUpdateTrust]}
      confirmLabel={t.approveUpdateButton}
      onApprove={onApprove}
      onCancel={onCancel}
      isBusy={busy}
    />
  )
}

/**
 * The question for an install waiting for the person's yes (a version from the Versions list, or a catalog entry
 * that listed less than its package). Always one question: a first install lists everything and says the plugin's
 * code runs here, more permissions show what is new and the full list, and a version asking for nothing new asks
 * shortly. Nothing is installed unless the person says yes, and then with exactly this list.
 */
function PendingApprovalDialog({ name, pending, plugins }: { name: string; pending: PendingPermissionApproval; plugins: PluginsState }) {
  const t = useT().plugins
  const displayName = findInventoryDisplayName(plugins.data, name)
  const { kind, version, requested, installed, installedVersion } = pending
  const everything = describePluginPermissions(requested, false)
  const common = { onApprove: () => void plugins.approvePermissions(name), onCancel: () => plugins.cancelApproval(name), isBusy: pending.isBusy, error: pending.error }
  if (!installed) {
    return (
      <PermissionApprovalDialog
        {...common}
        title={t.approveInstallTitle(displayName, version)}
        intro={kind === 'version' ? t.approveFirstInstallIntro(displayName, version) : t.approvePackageIntro(displayName, version)}
        added={[]}
        removed={[]}
        everything={everything}
        notes={[t.installTrustNote]}
        confirmLabel={t.approveInstallButton}
      />
    )
  }
  const { added, removed } = describeChanges(requested, installed)
  if (kind === 'version' && added.length === 0) {
    return (
      <PermissionApprovalDialog
        {...common}
        title={t.approveSwitchTitle(version, installedVersion ?? '')}
        intro={t.approveSwitchIntro}
        added={[]}
        removed={removed}
        everything={[]}
        notes={[]}
        confirmLabel={t.useVersion(version)}
      />
    )
  }
  const intro = kind === 'version' ? t.approveVersionIntro(displayName, version) : t.approvePackageIntro(displayName, version)
  return (
    <PermissionApprovalDialog
      {...common}
      title={t.approveUpdateTitle(displayName)}
      intro={intro}
      added={added}
      removed={removed}
      everything={everything}
      notes={added.length > 0 ? [kind === 'update' ? t.approveUpdateTrust : t.approveVersionTrust] : []}
      confirmLabel={kind === 'update' ? t.approveUpdateButton : t.approveInstallButton}
    />
  )
}

/** The question of an install waiting for the person's yes, for screens that show their own progress and errors. */
export function PluginApprovalPrompt({ pluginName, plugins }: { pluginName: string; plugins: PluginsState }) {
  const pending = plugins.approvalByName[pluginName]
  return pending ? <PendingApprovalDialog name={pluginName} pending={pending} plugins={plugins} /> : null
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
      <PluginApprovalPrompt pluginName={pluginName} plugins={plugins} />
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
