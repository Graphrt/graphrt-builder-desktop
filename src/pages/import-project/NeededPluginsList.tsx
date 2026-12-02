import type { PluginNeed, PluginNeedState } from '@/api/projectTypes'
import { StatusDot, type StatusDotTone } from '@/components/ui'
import { useT } from '@/i18n'

const tones: Record<PluginNeedState, StatusDotTone> = {
  project: 'brand',
  installed: 'ok',
  catalog: 'amber',
  newerApp: 'danger',
  missing: 'danger',
}

/**
 * The Check step's "Plugins it needs": every plugin the workflows use and where it comes from,
 * so the first test asking to install catalog plugins is no surprise.
 */
export function NeededPluginsList({ plugins }: { plugins: PluginNeed[] }) {
  const t = useT().projects
  const stateLabels: Record<PluginNeedState, string> = {
    project: t.neededPluginProject,
    installed: t.neededPluginInstalled,
    catalog: t.neededPluginCatalog,
    newerApp: t.neededPluginNewerApp,
    missing: t.neededPluginMissing,
  }
  return (
    <ul className="m-0 flex list-none flex-col gap-1.5 p-0">
      {plugins.map((plugin) => (
        <li key={plugin.name} className="flex flex-wrap items-center gap-2">
          <StatusDot tone={tones[plugin.state]} />
          <span className="font-medium">{plugin.displayName}</span>
          <span className={plugin.state === 'missing' || plugin.state === 'newerApp' ? 'text-[12px] text-danger' : 'text-[12px] text-ink-2'}>{stateLabels[plugin.state]}</span>
        </li>
      ))}
    </ul>
  )
}
