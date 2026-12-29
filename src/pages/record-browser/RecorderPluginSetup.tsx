import { useState } from 'react'
import { Link } from 'react-router-dom'
import { browserAutomationPlugin } from '@/api/browserRecorder'
import { listInstalledPlugins, setPluginTrusted } from '@/api/plugins'
import type { PluginPermissions } from '@/api/pluginTypes'
import { Badge, Button } from '@/components/ui'
import { useBrowserRuntime } from '@/hooks/useBrowserRuntime'
import { usePlugins } from '@/hooks/usePlugins'
import { isPluginRuntimeMissing, usePluginRuntime } from '@/hooks/usePluginRuntime'
import { messages, useT } from '@/i18n'
import { describeError } from '@/lib/agentDisplay'
import { pluginDetailPath, routePaths } from '@/routes'
import { PluginOperationFeedback } from '../plugins/PluginActions'
import { buildPluginListItems, describePermissionChips } from '../plugins/pluginDisplay'
import { Notice } from './Notice'

/** What is still missing before a recording can start: the plugin, the person's OK for it, or its browser. */
export type RecorderSetupNeed = 'install' | 'trust' | 'browser'

interface RecorderPluginSetupProps {
  need: RecorderSetupNeed
  /**
   * Something changed (installed, trusted, browser downloaded): the page checks again. `note` is what went wrong on
   * the way when the plugin did get installed (its browser did not download, for one); the page keeps showing it.
   */
  onChanged: (note?: string) => void
}

/**
 * New agent › Record a browser task, when the plugin is not ready: one button per missing piece.
 * "Install and turn on" installs it from the catalog (it is `experimental`, so the catalog offers its
 * beta), downloads its Chromium with it and then trusts it with exactly the permissions shown here; the
 * page then goes on to the wizard. A browser that fails to download leaves the plugin installed and says
 * why, with a button to try again.
 */
export function RecorderPluginSetup({ need, onChanged }: RecorderPluginSetupProps) {
  if (need === 'install') return <InstallPanel onChanged={onChanged} />
  if (need === 'trust') return <TrustPanel onChanged={onChanged} />
  return <BrowserPanel onChanged={onChanged} />
}

function InstallPanel({ onChanged }: { onChanged: (note?: string) => void }) {
  const t = useT().browserRecorder
  const plugins = usePlugins()
  const pluginRuntime = usePluginRuntime()
  const [trustFailure, setTrustFailure] = useState<string | null>(null)
  const [working, setWorking] = useState(false)
  const inventory = plugins.data
  const item = inventory ? buildPluginListItems(inventory.catalog, inventory.installed).find((candidate) => candidate.name === browserAutomationPlugin) : undefined

  if (plugins.error || (inventory && !item)) return <Problem text={t.setupCatalogMissing} to={routePaths.plugins} label={t.openPlugins} />
  if (!item) return <p className="m-0 text-muted">{messages().plugins.loadingPlugin('Browser automation')}</p>
  if (item.needsNewerApp) return <Problem text={t.setupNeedsNewerApp} to={routePaths.plugins} label={t.openPlugins} />

  const chips = describePermissionChips(item.permissions, item.needsBrowser)
  const maturity = item.maturity === 'experimental' ? t.setupExperimental : null
  const permissions: PluginPermissions = item.permissions

  async function install() {
    if (!item) return
    setWorking(true)
    setTrustFailure(null)
    // Resolves once it is installed, also after the person approved a package that asks for more than the catalog listed.
    const failure = await plugins.install(item.name, permissions, { withPluginRuntime: isPluginRuntimeMissing(pluginRuntime), withBrowser: item.needsBrowser })
    try {
      // An install that failed before the plugin existed has nothing to trust: its own error stays shown below.
      const installedPlugin = (await listInstalledPlugins().catch(() => [])).find((plugin) => plugin.name === item.name)
      // Trusted with what the installed package asks for: what the person approved, in the card or in the question.
      if (installedPlugin) await trustIfInstalled(item.name, installedPlugin.permissions, onChanged, setTrustFailure, failure)
    } finally {
      setWorking(false)
    }
  }

  const busy = working || plugins.operationByName[item.name] !== undefined
  return (
    <div className="flex flex-col gap-3">
      <div className="flex flex-wrap items-center gap-2">
        <b className="text-[15px] font-semibold">{t.setupInstallTitle}</b>
        {maturity && <Badge tone="amber">{maturity}</Badge>}
      </div>
      <p className="m-0 text-body">{t.setupInstallIntro}</p>
      {item.warning && <Notice tone="warn">{item.warning}</Notice>}
      {chips.length > 0 && <p className="m-0 text-[13px] text-muted">{t.setupAsks(chips.join(', ').toLowerCase())}</p>}
      {item.needsBrowser && <p className="m-0 text-[13px] text-muted">{messages().plugins.browserInstallNote}</p>}
      <PluginOperationFeedback pluginName={item.name} plugins={plugins} />
      {trustFailure && <Notice tone="error">{trustFailure}</Notice>}
      <div>
        <Button disabled={busy} onClick={() => void install()}>
          {busy ? t.setupInstalling : t.setupInstallButton}
        </Button>
      </div>
      <Link to={pluginDetailPath(item.name)} className="text-[13px] font-semibold text-brand-strong">
        {t.openPlugin}
      </Link>
    </div>
  )
}

/** Trusts `name` with the permissions that were on screen; the backend refuses a plugin that asks for more. */
async function trustIfInstalled(
  name: string,
  permissions: PluginPermissions,
  onChanged: (note?: string) => void,
  fail: (message: string) => void,
  note?: string | null,
): Promise<void> {
  try {
    await setPluginTrusted(name, true, permissions)
  } catch (error) {
    fail(messages().browserRecorder.setupTrustFailed(describeError(error)))
  } finally {
    // Installed or not, the page looks again and shows what is still missing (a browser that did not download, for one).
    onChanged(note ?? undefined)
  }
}

function TrustPanel({ onChanged }: { onChanged: (note?: string) => void }) {
  const t = useT().browserRecorder
  const plugins = usePlugins()
  const [working, setWorking] = useState(false)
  const [failure, setFailure] = useState<string | null>(null)
  const installed = plugins.data?.installed.find((plugin) => plugin.name === browserAutomationPlugin)

  async function trust() {
    if (!installed) return
    setWorking(true)
    setFailure(null)
    await trustIfInstalled(installed.name, installed.permissions, onChanged, setFailure)
    setWorking(false)
  }

  return (
    <div className="flex flex-col gap-3">
      <p className="m-0 text-body">{t.setupTrustIntro}</p>
      {failure && <Notice tone="error">{failure}</Notice>}
      <div>
        <Button disabled={working || !installed} onClick={() => void trust()}>
          {working ? t.setupTrusting : t.setupTrustButton}
        </Button>
      </div>
    </div>
  )
}

function BrowserPanel({ onChanged }: { onChanged: (note?: string) => void }) {
  const t = useT().browserRecorder
  const browser = useBrowserRuntime(browserAutomationPlugin)
  const pluginRuntime = usePluginRuntime()

  async function download() {
    if (isPluginRuntimeMissing(pluginRuntime)) await pluginRuntime.install()
    await browser.install()
    onChanged()
  }

  return (
    <div className="flex flex-col gap-3">
      <p className="m-0 text-body">{t.setupBrowserIntro}</p>
      {browser.isInstalling && (
        <span role="status" className="text-[13px] text-ink-2">
          {browser.progressText ?? t.setupBrowserDownloading}
        </span>
      )}
      {browser.installError && <Notice tone="error">{t.setupBrowserFailed(browser.installError)}</Notice>}
      {pluginRuntime.installError && <Notice tone="error">{pluginRuntime.installError}</Notice>}
      <div>
        <Button disabled={browser.isInstalling || pluginRuntime.isInstalling} onClick={() => void download()}>
          {browser.isInstalling ? t.setupBrowserDownloading : t.setupBrowserButton}
        </Button>
      </div>
    </div>
  )
}

function Problem({ text, to, label }: { text: string; to: string; label: string }) {
  return (
    <div className="flex flex-col items-start gap-3">
      <Notice tone="warn">{text}</Notice>
      <Link to={to} className="text-[14px] font-semibold text-brand-strong">
        {label}
      </Link>
    </div>
  )
}
