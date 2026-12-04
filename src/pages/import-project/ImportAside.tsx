import { Icon, type IconName } from '@/components/ui'
import { useT } from '@/i18n'
import type { ImportStage } from './ImportStepper'

interface AsideItem {
  icon: IconName
  title: string
  body: string
}

/**
 * The short notes beside the wizard card (under it on a narrow window): what to know at this step,
 * so the card itself stays about the one thing to do.
 */
export function ImportAside({ stage, studio }: { stage: ImportStage; studio: boolean }) {
  const t = useT().projects
  const items: Record<ImportStage, { title: string; items: AsideItem[] }> = {
    folder: {
      title: t.asideSourceTitle,
      items: [
        { icon: 'search', title: t.asideNothingRunsTitle, body: t.asideNothingRunsBody },
        studio
          ? { icon: 'file', title: t.asideCopyTitle, body: t.asideCopyBody }
          : { icon: 'monitor', title: t.asideReadsFolderTitle, body: t.asideReadsFolderBody },
      ],
    },
    check: {
      title: t.asideCheckTitle,
      items: [
        { icon: 'plug', title: t.asideApproveTitle, body: t.asideApproveBody },
        { icon: 'clock', title: t.asideCredentialsTitle, body: t.asideCredentialsBody },
      ],
    },
    import: {
      title: t.asideImportTitle,
      items: [{ icon: 'clock', title: t.asideKeepOpenTitle, body: t.asideKeepOpenBody }],
    },
  }
  const content = items[stage]
  return (
    <aside aria-label={content.title} className="flex min-w-0 flex-col gap-4 rounded-[14px] border border-line bg-subtle p-5 lg:sticky lg:top-6">
      <h2 className="m-0 text-[14px] font-semibold text-ink">{content.title}</h2>
      <ul className="m-0 flex list-none flex-col gap-4 p-0">
        {content.items.map((item) => (
          <li key={item.title} className="flex items-start gap-3">
            <span aria-hidden="true" className="flex size-8 shrink-0 items-center justify-center rounded-full bg-brand-soft text-brand">
              <Icon name={item.icon} size={16} />
            </span>
            <span className="flex min-w-0 flex-col gap-0.5">
              <span className="text-[13px] font-semibold text-ink">{item.title}</span>
              <span className="text-[13px] leading-[1.45] text-body">{item.body}</span>
            </span>
          </li>
        ))}
      </ul>
    </aside>
  )
}
