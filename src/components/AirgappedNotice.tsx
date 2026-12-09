import { useT } from '@/i18n'

/** One short line saying why something is missing in a Studio that runs without the internet. */
export function AirgappedNotice({ what, className }: { what: 'publish' | 'connectors'; className?: string }) {
  const t = useT().studio.airgapped
  return (
    <p role="note" className={className ?? 'm-0 text-[13px] leading-snug text-muted'}>
      {t[what]}
    </p>
  )
}
