import { useT } from '@/i18n'

interface PluginDesktopOnlyNoticeProps {
  /** `id` of the note, so the disabled Install button can point at it (`aria-describedby`). */
  id: string
  pluginLabel: string
  /** The catalog's sentence that says why the plugin needs the person's own computer. */
  reason: string
  /** Lines up with the buttons it explains: right on the plugin page, left on a card. */
  align?: 'start' | 'end'
}

/**
 * Says in Graphrt Studio that a plugin only runs in the desktop app, and why. Shown where Install
 * would be; that button is disabled.
 */
export function PluginDesktopOnlyNotice({ id, pluginLabel, reason, align = 'start' }: PluginDesktopOnlyNoticeProps) {
  const t = useT().plugins
  const alignment = align === 'end' ? 'items-end text-right' : 'items-start text-left'
  return (
    <div id={id} role="note" aria-label={t.desktopOnlyNoticeLabel(pluginLabel)} className={`flex flex-col gap-1 ${alignment}`}>
      <span className="text-[13px] font-semibold leading-normal text-amber-deep">{t.desktopOnlyTitle}</span>
      <span className="text-[12px] leading-normal text-body">{reason}</span>
    </div>
  )
}
