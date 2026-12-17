import { useEffect, useState } from 'react'
import { getSlackEventsSetup, getTeamsSetup, getWhatsAppBusinessSetup } from '@/api/channels'
import type { OnlineFeatures } from '@/api/deployTypes'
import { forgetOnlineChatApp, getOnlineChatApps, saveOnlineChatApps } from '@/api/studioPublish'
import { Button, LinkButton } from '@/components/ui'
import { useT } from '@/i18n'
import { plainErrorMessage } from '@/pages/deploy/deployDisplay'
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

/**
 * Telegram on the published chatbot: Telegram posts to it (a webhook the publish sets up), so the bot's token is
 * all it needs. The token is typed here by the owner, kept encrypted on the server and never shown again.
 */
function TelegramRow({ agentId, features, onChange }: { agentId: string; features: OnlineFeatures; onChange: (features: OnlineFeatures) => void }) {
  const t = useT().studio.publish
  const place = t.place
  const [saved, setSaved] = useState<boolean | null>(null)
  const [token, setToken] = useState('')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  useEffect(() => {
    let isCurrent = true
    void getOnlineChatApps(agentId).then(
      (status) => isCurrent && setSaved(status.telegram),
      () => isCurrent && setSaved(false),
    )
    return () => {
      isCurrent = false
    }
  }, [agentId])
  async function run(action: () => Promise<{ telegram: boolean }>, turnOn: boolean) {
    setBusy(true)
    setError(null)
    try {
      const status = await action()
      setSaved(status.telegram)
      setToken('')
      onChange({ ...features, telegram: status.telegram && turnOn })
    } catch (failure) {
      setError(plainErrorMessage(failure))
    } finally {
      setBusy(false)
    }
  }
  if (saved === null) return null
  return (
    <li className="flex flex-col gap-2 rounded-[10px] bg-subtle px-3 py-2">
      {saved ? (
        <div className="flex items-center justify-between gap-3">
          <label className="flex cursor-pointer items-center gap-2.5">
            <input type="checkbox" checked={features.telegram} onChange={(event) => onChange({ ...features, telegram: event.target.checked })} className="size-4 accent-[var(--color-ink)]" />
            <span className="text-[13px] font-medium">{t.telegramTitle}</span>
          </label>
          <Button size="sm" variant="ghost" onClick={() => void run(() => forgetOnlineChatApp(agentId, 'telegram'), false)} disabled={busy}>
            {place.remove}
          </Button>
        </div>
      ) : (
        <div className="flex flex-col gap-2">
          <label className="flex flex-col gap-1.5 text-[13px] font-medium">
            {t.telegramAddToken}
            <input
              type="password"
              value={token}
              onChange={(event) => setToken(event.target.value)}
              autoComplete="off"
              spellCheck={false}
              className="box-border h-10 w-full rounded-[9px] border border-line-strong bg-surface px-3 text-[14px] text-ink outline-none focus:border-ink"
            />
            <span className="text-[12px] font-normal text-muted">{t.telegramTokenHint}</span>
          </label>
          <div>
            <Button size="sm" variant="secondary" onClick={() => void run(() => saveOnlineChatApps(agentId, { telegramToken: token }), true)} disabled={busy || token.trim().length === 0}>
              {busy ? place.saving : place.save}
            </Button>
          </div>
        </div>
      )}
      {error !== null && (
        <span role="alert" className="text-[13px] text-danger">
          {error}
        </span>
      )}
    </li>
  )
}

interface StudioChannelsCardProps {
  agentId: string
  features: OnlineFeatures
  onChange: (features: OnlineFeatures) => void
}

/**
 * "Answer in chat apps" on the Publish page, for a chatbot: WhatsApp Business, Slack, Teams and Telegram.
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
        <TelegramRow agentId={agentId} features={features} onChange={onChange} />
      </ul>
    </section>
  )
}
