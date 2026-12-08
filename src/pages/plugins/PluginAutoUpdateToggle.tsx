import { Switch } from '@/components/ui'
import { useAppSettings } from '@/pages/settings/useAppSettings'
import { useT } from '@/i18n'

/**
 * "Update automatically" in the catalog status, next to "Check for updates": a setting of the
 * catalog, not a filter. The same preference as Settings › Updates › "Automatically update plugins".
 * Hidden until the preferences load.
 */
export function PluginAutoUpdateToggle() {
  const t = useT().plugins
  const { appSettings, saveError, updateAppSetting } = useAppSettings()
  if (!appSettings) return null
  return (
    <div className="flex flex-col gap-0.5">
      <div className="inline-flex items-center gap-2 text-[13px] font-medium text-ink" title={t.autoUpdateHint}>
        <Switch checked={appSettings.autoUpdatePlugins} onChange={(isOn) => void updateAppSetting('autoUpdatePlugins', isOn)} ariaLabel={t.updateAutomatically} />
        <span aria-hidden="true">
          {t.updateAutomatically}
        </span>
      </div>
      {saveError && (
        <span role="alert" className="text-[12px] text-danger">
          {t.couldNotSave(saveError)}
        </span>
      )}
    </div>
  )
}
