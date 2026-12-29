import { useState } from 'react'
import { listPluginVersions } from '@/api/plugins'
import type { PluginVersionInfo } from '@/api/pluginTypes'
import { Badge, Button, Icon } from '@/components/ui'
import { useAsyncData } from '@/hooks/useAsyncData'
import type { PluginsState } from '@/hooks/usePlugins'
import { describeError } from '@/lib/agentDisplay'
import { messages } from '@/i18n'
import { DetailSection } from './PluginDetailSections'
import type { PluginListItem } from './pluginDisplay'

/**
 * What the marketplace says about a plugin, above everything else: the installed version was
 * withdrawn (yanked), or the plugin is deprecated. Both come from the signed marketplace head.
 */
export function PluginMarketplaceNotice({ item }: { item: PluginListItem }) {
  const t = messages().plugins
  if (item.installed?.turnedOffForSafety) {
    return (
      <div role="alert" className="flex gap-3 rounded-[14px] border border-danger-line bg-danger-tint px-4 py-3">
        <Icon name="alert" size={16} className="mt-px shrink-0 text-danger" />
        <div className="flex min-w-0 flex-col gap-0.5 text-[13px] leading-normal text-danger">
          <b className="font-semibold">{t.turnedOffTitle(item.installed.displayName)}</b>
          <span>{t.turnedOffBody(item.installed.version)}</span>
        </div>
      </div>
    )
  }
  const withdrawn = item.installed && item.installedVersionYanked ? item.installedVersionYanked : null
  if (!withdrawn && !item.deprecated) return null
  return (
    <div role="alert" className="flex gap-3 rounded-[14px] border border-amber-line-2 bg-amber-tint px-4 py-3">
      <Icon name="alert" size={16} className="mt-px shrink-0 text-amber" />
      <div className="flex min-w-0 flex-col gap-1 text-[13px] leading-normal text-amber-deep">
        {withdrawn && item.installed && (
          <div className="flex flex-col gap-0.5">
            <b className="font-semibold">{t.withdrawnTitle(item.installed.version)}</b>
            <span>{t.withdrawnBody(withdrawn)}</span>
          </div>
        )}
        {item.deprecated && (
          <div className="flex flex-col gap-0.5">
            <b className="font-semibold">{t.deprecatedTitle}</b>
            <span>{item.deprecated}</span>
          </div>
        )}
      </div>
    </div>
  )
}

/** The small badge a plugin card shows for a withdrawn installed version or a deprecated plugin. */
export function pluginMarketplaceBadge(item: PluginListItem): string | null {
  const t = messages().plugins
  // The status badge already says why a plugin was turned off.
  if (item.installed?.turnedOffForSafety) return null
  if (item.installed && item.installedVersionYanked) return t.withdrawnBadge
  if (item.deprecated) return t.deprecatedBadge
  return null
}

/**
 * One version. "Use vX" first only looks at the package (downloaded and checked, nothing installed), then the page
 * asks once with what that package asks for (`PluginOperationFeedback`), so a catalog entry that lists less than
 * its package never blocks it. A failure before the question shows under the row, one after it in the question.
 */
function VersionRow({ info, item, plugins, onInstalled }: { info: PluginVersionInfo; item: PluginListItem; plugins: PluginsState; onInstalled: () => void }) {
  const t = messages().plugins
  const [isInstalling, setIsInstalling] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const canInstall = !info.installed && !info.yanked
  const isBusy = plugins.operationByName[item.name] !== undefined || plugins.approvalByName[item.name] !== undefined
  const isAsking = plugins.approvalByName[item.name] !== undefined

  async function install() {
    setIsInstalling(true)
    setError(null)
    try {
      const outcome = await plugins.installVersion(item.name, info.version)
      if (outcome.status === 'installed') onInstalled()
      // A no leaves nothing to say.
      if (outcome.status === 'failed') setError(t.versionInstallFailed(describeError(outcome.error)))
    } finally {
      setIsInstalling(false)
    }
  }

  return (
    <li className="flex flex-col gap-1.5 border-t border-chip py-2.5 first:border-t-0 first:pt-0">
      <div className="flex flex-wrap items-center gap-2">
        <span className={`font-mono text-[13px] ${info.yanked ? 'text-muted line-through' : ''}`}>v{info.version}</span>
        {info.latest && <Badge tone="ok">{t.versionLatest}</Badge>}
        {info.channel === 'beta' && <Badge tone="brand">{t.versionBeta}</Badge>}
        {info.installed && <Badge>{t.versionInstalledBadge}</Badge>}
        {canInstall && (
          <Button variant="secondary" size="sm" className="ml-auto" disabled={isBusy} onClick={() => void install()}>
            {isInstalling && !isAsking ? t.installingVersion : t.useVersion(info.version)}
          </Button>
        )}
      </div>
      {info.yanked && <span className="text-[12px] leading-normal text-amber-deep">{t.versionWithdrawn(info.yanked)}</span>}
      {error && (
        <span role="alert" className="text-[12px] text-danger">
          {error}
        </span>
      )}
    </li>
  )
}

/**
 * Every version the marketplace has (earlier ones, betas, withdrawn ones), in the plugin page's
 * side column, only when there is more than one. Picking one replaces the installed version, after the person
 * approves what it asks for beyond the installed one.
 */
export function PluginVersionsSection({ item, plugins }: { item: PluginListItem; plugins: PluginsState }) {
  const t = messages().plugins
  const installedVersion = item.installed?.version ?? null
  const versions = useAsyncData(() => (item.otherVersions ? listPluginVersions(item.name) : Promise.resolve([])), [item.name, item.otherVersions, installedVersion])
  if (!item.otherVersions || item.source === 'local') return null
  if (versions.data && versions.data.length <= 1) return null
  return (
    <DetailSection title={t.versionsTitle} hint={t.versionsHint}>
      {versions.error && <p className="m-0 text-[12px] text-danger">{t.versionsFailed(describeError(versions.error))}</p>}
      {!versions.data && !versions.error && <p className="m-0 text-[12px] text-muted">{t.versionsLoading}</p>}
      {versions.data && (
        <ul className="m-0 flex list-none flex-col p-0">
          {versions.data.map((info) => (
            <VersionRow key={info.version} info={info} item={item} plugins={plugins} onInstalled={() => void versions.reload()} />
          ))}
        </ul>
      )}
    </DetailSection>
  )
}
