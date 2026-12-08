import { Icon, joinClassNames, PillTabBadge } from '@/components/ui'
import { pluginCategoryLabels, type PluginCategory } from './pluginCategories'
import type { PluginFilter } from './pluginDisplay'
import { messages } from '@/i18n'
import { localizedRecord } from '@/i18n/localized'

const tabLabels: Readonly<Record<PluginFilter, string>> = localizedRecord(() => messages().plugins.tabs)
const tabOrder: PluginFilter[] = ['all', 'installed', 'updates', 'attention']

/** "All" and "Installed" always show; "Updates" and "Needs attention" only while they have something to show (or are open). */
export function visiblePluginTabs(counts: Record<PluginFilter, number>, activeFilter: PluginFilter): PluginFilter[] {
  return tabOrder.filter((filter) => filter === 'all' || filter === 'installed' || counts[filter] > 0 || filter === activeFilter)
}

/** Small count after a tab label; amber for updates and attention so they stand out. */
function TabCount({ filter, count, isActive }: { filter: PluginFilter; count: number; isActive: boolean }) {
  const isWarning = (filter === 'updates' || filter === 'attention') && count > 0
  if (isWarning) {
    return (
      <PillTabBadge isActive={false} isWarning>
        {count}
      </PillTabBadge>
    )
  }
  return <span className={joinClassNames('text-[12px] font-semibold', isActive ? 'text-ink-2' : 'text-muted')}>{count}</span>
}

interface PluginTabsProps {
  activeFilter: PluginFilter
  counts: Record<PluginFilter, number>
  onChange: (filter: PluginFilter) => void
}

/** The status of the list as one segmented control (All · Installed · Updates · Needs attention), apart from the category chips. */
export function PluginTabs({ activeFilter, counts, onChange }: PluginTabsProps) {
  return (
    <div role="group" aria-label={messages().plugins.showPlugins} className="inline-flex max-w-full gap-0.5 self-start overflow-x-auto rounded-[10px] bg-chip p-[3px]">
      {visiblePluginTabs(counts, activeFilter).map((filter) => {
        const isActive = activeFilter === filter
        return (
          <button
            key={filter}
            type="button"
            aria-pressed={isActive}
            onClick={() => onChange(filter)}
            className={joinClassNames(
              'inline-flex h-8 cursor-pointer items-center gap-1.5 rounded-[8px] border-0 px-3 text-[13px] font-medium whitespace-nowrap transition-colors',
              isActive ? 'bg-surface text-ink shadow-sm' : 'bg-transparent text-body hover:text-ink',
            )}
          >
            {tabLabels[filter]}
            {/* Keeps the accessible name "All 9", not "All9" (whitespace adds no flex item). */}{' '}
            <TabCount filter={filter} count={counts[filter]} isActive={isActive} />
          </button>
        )
      })}
    </div>
  )
}

/** The main tool with a large catalog: full width, above the filters. */
export function PluginSearchBox({ searchText, onChange }: { searchText: string; onChange: (searchText: string) => void }) {
  return (
    <label className="box-border flex h-11 w-full items-center gap-2.5 rounded-[12px] border border-line-strong bg-surface px-3.5 text-muted transition-colors hover:border-line-heavy focus-within:border-teal focus-within:ring-2 focus-within:ring-teal/40">
      <Icon name="search" size={17} />
      <input
        type="search"
        aria-label={messages().plugins.searchPlugins}
        placeholder={messages().plugins.searchPlaceholder}
        value={searchText}
        onChange={(event) => onChange(event.target.value)}
        className="h-full min-w-0 flex-1 border-0 bg-transparent text-[14px] text-ink outline-none"
      />
    </label>
  )
}

interface PluginCategoryChipsProps {
  /** Categories present in the current results, with their counts, in display order. */
  categoryCounts: Array<{ category: PluginCategory; count: number }>
  activeCategory: PluginCategory | null
  onChange: (category: PluginCategory | null) => void
}

function categoryChipClassNames(isActive: boolean): string {
  return joinClassNames(
    'inline-flex h-7 shrink-0 cursor-pointer items-center gap-1.5 rounded-full border px-2.5 text-[12px] font-medium whitespace-nowrap bg-transparent transition-colors',
    isActive ? 'border-teal bg-brand-soft text-brand-strong' : 'border-line-strong text-ink-2 hover:border-line-heavy hover:bg-subtle',
  )
}

/** A "Category" label and light outline chips on one row that scrolls sideways on a narrow screen; hidden when everything is in one category. */
export function PluginCategoryChips({ categoryCounts, activeCategory, onChange }: PluginCategoryChipsProps) {
  if (categoryCounts.length < 2 && activeCategory === null) return null
  return (
    <div className="flex items-center gap-3">
      <span aria-hidden="true" className="shrink-0 text-[12px] font-semibold tracking-wide text-muted uppercase">
        {messages().plugins.category}
      </span>
      <div role="group" aria-label={messages().plugins.categoryGroup} className="-my-1 flex min-w-0 flex-1 gap-1.5 overflow-x-auto py-1 [scrollbar-width:none] [&::-webkit-scrollbar]:hidden">
        <button type="button" aria-pressed={activeCategory === null} onClick={() => onChange(null)} className={categoryChipClassNames(activeCategory === null)}>
          {messages().plugins.anyCategory}
        </button>
        {categoryCounts.map(({ category, count }) => (
          <button
            key={category}
            type="button"
            aria-pressed={activeCategory === category}
            onClick={() => onChange(activeCategory === category ? null : category)}
            className={categoryChipClassNames(activeCategory === category)}
          >
            {pluginCategoryLabels[category]}
            <span className={activeCategory === category ? 'text-brand' : 'text-muted'}>{count}</span>
          </button>
        ))}
      </div>
    </div>
  )
}
