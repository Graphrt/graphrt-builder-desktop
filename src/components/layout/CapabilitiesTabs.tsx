import { useEffect } from 'react'
import { Link } from 'react-router-dom'
import { joinClassNames } from '@/components/ui/cn'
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
    <div className="flex flex-col gap-1">
      <p className="m-0 text-[13px] font-semibold tracking-wide text-muted uppercase">{t.capabilities}</p>
      <nav aria-label={t.capabilities} className="-mb-px flex flex-wrap items-end gap-x-6 border-b border-line-strong">
        {capabilityTabs().map((tab) => {
          const isActive = tab.key === active
          return (
            <Link
              key={tab.key}
              to={tab.path}
              aria-current={isActive ? 'page' : undefined}
              className={joinClassNames(
                'inline-flex h-11 items-center border-b-[3px] text-[15px] font-semibold whitespace-nowrap !no-underline',
                'focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-brand',
                isActive ? 'border-teal !text-ink' : 'border-transparent !text-muted hover:border-line-heavy hover:!text-ink',
              )}
            >
              {t[tab.key]}
            </Link>
          )
        })}
      </nav>
    </div>
  )
}
