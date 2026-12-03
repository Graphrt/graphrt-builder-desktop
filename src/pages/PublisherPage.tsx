import { Link, useParams } from 'react-router-dom'
import { AppShell, PageFrame, pageTitleClassName } from '@/components/layout'
import { Badge, Icon } from '@/components/ui'
import { usePlugins } from '@/hooks/usePlugins'
import { describeError } from '@/lib/agentDisplay'
import { routePaths } from '@/routes'
import { messages } from '@/i18n'
import { PluginCardGrid } from './PluginsPage'
import { buildPluginListItems, formatCount } from './plugins/pluginDisplay'

function BackLink() {
  return (
    <Link to={routePaths.plugins} className="inline-flex items-center gap-1.5 self-start text-[13px] font-medium no-underline !text-ink-2 hover:!text-ink">
      <Icon name="arrowLeft" size={14} />
      {messages().plugins.allPlugins}
    </Link>
  )
}

function PublisherContent({ publisherSlug }: { publisherSlug: string }) {
  const plugins = usePlugins()
  const t = messages().plugins
  if (plugins.error) {
    return (
      <p role="alert" className="m-0 text-[13px] text-danger">
        {t.couldNotLoadPlugins(describeError(plugins.error))}
      </p>
    )
  }
  if (!plugins.data) return <p className="m-0 text-muted">{t.publisherLoading}</p>
  const items = buildPluginListItems(plugins.data.catalog, plugins.data.installed).filter((item) => item.publisherSlug === publisherSlug)
  if (items.length === 0) return <p className="m-0 text-muted">{t.publisherNotFound(publisherSlug)}</p>
  const displayName = publisherSlug === 'graphrt' ? 'Graphrt' : (items.find((item) => item.publisher)?.publisher ?? publisherSlug)
  const downloads = items.reduce((total, item) => total + (item.downloads?.total ?? 0), 0)
  const hasDownloads = items.some((item) => item.downloads)
  return (
    <>
      <header className="flex flex-col gap-2">
        <h1 className={`${pageTitleClassName} [overflow-wrap:anywhere]`}>{displayName}</h1>
        <div className="flex flex-wrap items-center gap-x-2 gap-y-1.5 text-[13px] text-muted">
          <Badge tone={publisherSlug === 'graphrt' ? 'brand' : 'neutral'}>{publisherSlug === 'graphrt' ? t.publisherOfficial : t.publisherReviewed}</Badge>
          <span>{t.publisherPlugins(items.length)}</span>
          {hasDownloads && <span>· {t.downloadsShort(formatCount(downloads))}</span>}
        </div>
        <p className="m-0 max-w-[640px] text-[13px] leading-normal text-body">{publisherSlug === 'graphrt' ? t.publisherOfficialNote : t.publisherReviewedNote}</p>
      </header>
      <PluginCardGrid items={items} plugins={plugins} listSearch="" resetKey={publisherSlug} />
    </>
  )
}

/**
 * A publisher's page (`/plugins/publisher/:publisherSlug`), opened from the publisher name on a
 * plugin page: who it is, how many plugins and downloads, and its plugins as the usual cards.
 * Built from the catalog the app already has (verified), so it needs no extra request.
 */
export function PublisherPage() {
  const { publisherSlug = '' } = useParams()
  return (
    <AppShell activeNav="plugins">
      <PageFrame>
        <BackLink />
        <PublisherContent publisherSlug={publisherSlug} />
      </PageFrame>
    </AppShell>
  )
}
