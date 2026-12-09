import { useState } from 'react'
import type { MissingPlugin } from '@/api/pluginTypes'
import { Button } from '@/components/ui'
import { usePlugins } from '@/hooks/usePlugins'
import { messages } from '@/i18n'
import { PluginDesktopOnlyNotice } from '../plugins/PluginDesktopOnlyNotice'
import { PluginOperationFeedback } from '../plugins/PluginActions'
import { InstallApproval } from '../plugins/PluginCatalogCard'
import { buildPluginListItems } from '../plugins/pluginDisplay'

/**
 * Under a ready-made agent that waits for plugins it uses: one "Install <plugin>" button per
 * missing plugin. It is the Plugins page's own install: the button opens the same approval
 * (what the plugin asks for, starts untrusted) and installs only on its second click. When
 * the install is done the New agent screen reloads its cards and the agent becomes usable.
 */
export function MissingPluginInstall({ missingPlugins }: { missingPlugins: MissingPlugin[] }) {
  const plugins = usePlugins()
  const [approvingName, setApprovingName] = useState<string | null>(null)
  const items = buildPluginListItems(plugins.data?.catalog ?? null, plugins.data?.installed ?? [])
  const t = messages().plugins
  return (
    <span className="flex flex-col gap-2">
      {missingPlugins.map((missing) => {
        const item = items.find((candidate) => candidate.name === missing.name)
        const isApproving = approvingName === missing.name && item !== undefined
        return (
          <span key={missing.name} className="flex flex-col gap-1.5">
            {isApproving ? (
              <InstallApproval item={item} plugins={plugins} onCancel={() => setApprovingName(null)} />
            ) : (
              <span>
                <Button
                  size="sm"
                  aria-label={t.installPlugin(missing.displayName)}
                  // The catalog entry says what the plugin asks for; without it (offline) nothing can be approved.
                  disabled={item === undefined || Boolean(item.needsNewerApp) || Boolean(item.desktopOnlyHere)}
                  onClick={() => setApprovingName(missing.name)}
                >
                  {t.installPlugin(missing.displayName)}
                </Button>
              </span>
            )}
            {item?.desktopOnlyHere && !item.installed && <PluginDesktopOnlyNotice id={`desktop-only-${missing.name}`} pluginLabel={missing.displayName} reason={item.desktopOnlyHere} />}
            <PluginOperationFeedback pluginName={missing.name} plugins={plugins} />
          </span>
        )
      })}
    </span>
  )
}
