import { useEffect } from 'react'
import { Link } from 'react-router-dom'
import { pillTabClassNames } from '@/components/ui'
import { capabilityTabs, rememberCapability, type CapabilityKey } from '@/lib/capabilities'
import { useT } from '@/i18n'

/**
 * The tabs of the Capabilities area, at the top of Connections, Plugins, Skills and Knowledge:
 * one place for everything the agents can reach and use, each tab its own page. Opening a page
 * remembers it as the one the sidebar's "Capabilities" goes to.
 */
export function CapabilitiesTabs({ active }: { active: CapabilityKey }) {
  const t = useT().shell.nav
  useEffect(() => rememberCapability(active), [active])
  return (
    <nav aria-label={t.capabilities} className="flex flex-wrap items-center gap-2">
      {capabilityTabs().map((tab) => (
        <Link key={tab.key} to={tab.path} aria-current={tab.key === active ? 'page' : undefined} className={pillTabClassNames(tab.key === active, 'sm')}>
          {t[tab.key]}
        </Link>
      ))}
    </nav>
  )
}
