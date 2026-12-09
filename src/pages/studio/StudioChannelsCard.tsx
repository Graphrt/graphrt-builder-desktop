import { useEffect, useState } from 'react'
import { getSlackEventsSetup, getTeamsSetup, getWhatsAppBusinessSetup } from '@/api/channels'
import type { OnlineFeatures } from '@/api/deployTypes'
import { LinkButton } from '@/components/ui'
import { useT } from '@/i18n'
import { agentPath } from '@/routes'

type ChannelKey = 'whatsapp' | 'slack' | 'teams'

/** Whether a chat app is ready (its values are saved) or still needs them; null while it is read. */
type Saved = Record<ChannelKey, boolean> | null

/** The chat apps whose values the chatbot has saved. A failed read counts as not saved. */
function useSavedChannels(agentId: string): Saved {
  const [saved, setSaved] = useState<Saved>(null)
  useEffect(() => {
    let isCurrent = true
    const read = async (load: () => Promise<{ saved: boolean }>) => load().then((setup) => setup.saved, () => false)
    void Promise.all([read(() => getWhatsAppBusinessSetup(agentId)), read(() => getSlackEventsSetup(agentId)), read(() => getTeamsSetup(agentId))]).then(([whatsapp, slack, teams]) => {
      if (isCurrent) setSaved({ whatsapp, slack, teams })
    })
    return () => {
      isCurrent = false
    }
  }, [agentId])
  return saved
}

interface StudioChannelsCardProps {
  agentId: string
  features: OnlineFeatures
  onChange: (features: OnlineFeatures) => void
}

/**
 * "Answer in chat apps" on the Publish page, for a chatbot: WhatsApp Business, Slack and Teams.
 * An app that has its values saved is a checkbox, one that has not links to the chatbot's Connect step.
 */
export function StudioChannelsCard({ agentId, features, onChange }: StudioChannelsCardProps) {
  const t = useT().studio.publish
  const words = useT().channels
  const saved = useSavedChannels(agentId)
  const rows: Array<{ key: ChannelKey; title: string; connect: string }> = [
    { key: 'whatsapp', title: words.onlineWhatsAppTitle, connect: 'business' },
    { key: 'slack', title: words.onlineSlackTitle, connect: 'slack' },
    { key: 'teams', title: words.onlineTeamsTitle, connect: 'teams' },
  ]
  return (
    <section aria-label={t.channelsTitle} className="flex flex-col gap-2 rounded-[14px] border border-line bg-surface p-4">
      <h3 className="m-0 text-[14px] font-semibold">{t.channelsTitle}</h3>
      <span className="text-[13px] leading-normal text-body">{t.channelsDetail}</span>
      <ul className="m-0 flex list-none flex-col gap-2 p-0">
        {rows.map((row) => {
          const isSaved = saved?.[row.key] ?? false
          return (
            <li key={row.key} className="flex items-center justify-between gap-3 rounded-[10px] bg-subtle px-3 py-2">
              {isSaved || features[row.key] ? (
                <label className="flex cursor-pointer items-center gap-2.5">
                  <input type="checkbox" checked={features[row.key]} onChange={(event) => onChange({ ...features, [row.key]: event.target.checked })} className="size-4 accent-[var(--color-ink)]" />
                  <span className="text-[13px] font-medium">{row.title}</span>
                </label>
              ) : (
                <>
                  <span className="text-[13px] font-medium">{row.title}</span>
                  {saved !== null && (
                    <LinkButton to={`${agentPath('connectWhatsApp', agentId)}?channel=${row.connect}`} size="sm" variant="secondary">
                      {t.channelSetUp}
                    </LinkButton>
                  )}
                </>
              )}
            </li>
          )
        })}
      </ul>
    </section>
  )
}
