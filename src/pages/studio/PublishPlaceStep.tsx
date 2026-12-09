import { useState, type ReactNode } from 'react'
import type { CloudPlace } from '@/api/deployTypes'
import type { AlwaysOnTarget, ChatAppsStatus, StudioPlace, StudioPublishInfo } from '@/api/studioPublish'
import { connectFlyAccount, connectGoogleServiceAccount, forgetOnlineChatApp, saveOnlineChatApps } from '@/api/studioPublish'
import { Button, Icon } from '@/components/ui'
import { useT } from '@/i18n'
import { GoogleCloudPlacePicker } from '@/pages/deploy/GoogleCloudPlacePicker'
import { plainErrorMessage } from '@/pages/deploy/deployDisplay'

/** How the always-on copy runs: all the time, or asleep until the next call. */
export type AlwaysOnStyle = 'always_on' | 'scale_to_zero'

const inputClassName = 'box-border h-10 w-full rounded-[9px] border border-line-strong bg-surface px-3 text-[14px] text-ink outline-none focus:border-ink'
const flyTokensPage = 'https://fly.io/user/personal_access_tokens'

/** Whether the always-on target has what it needs: a saved key (and a project for Google Cloud). */
export function alwaysOnBlockedReason(
  place: StudioPlace,
  target: AlwaysOnTarget,
  info: StudioPublishInfo,
  connectedNow: { fly: boolean; googleCloud: boolean },
  cloudPlace: CloudPlace | null,
  words: { fly: string; google: string },
): string | null {
  if (place !== 'always_on') return null
  if (target === 'fly' && !(info.alwaysOn.fly.connected || connectedNow.fly)) return words.fly
  if (target === 'google_cloud' && !((info.alwaysOn.googleCloud.connected || connectedNow.googleCloud) && cloudPlace !== null)) return words.google
  return null
}

function TextField({ label, hint, value, onChange, type = 'text' }: { label: string; hint?: string; value: string; onChange: (value: string) => void; type?: string }) {
  return (
    <label className="flex flex-col gap-1.5 text-[13px] font-medium text-ink-2">
      {label}
      <input type={type} value={value} onChange={(event) => onChange(event.target.value)} className={inputClassName} autoComplete="off" spellCheck={false} />
      {hint && <span className="text-[12px] font-normal text-muted">{hint}</span>}
    </label>
  )
}

interface PlaceOptionProps {
  checked: boolean
  title: string
  body: string
  onSelect: () => void
  children?: ReactNode
}

/** One of the two places: a radio the whole card selects, with its own choices under it once chosen. */
function PlaceOption({ checked, title, body, onSelect, children }: PlaceOptionProps) {
  return (
    <div className={`flex flex-col gap-3 rounded-[14px] border p-4 ${checked ? 'border-ink bg-surface' : 'border-line bg-surface'}`}>
      <label className="flex cursor-pointer items-start gap-3">
        <input type="radio" name="studio-place" checked={checked} onChange={onSelect} className="mt-1 size-4 shrink-0 accent-ink" />
        <span className="flex flex-col gap-1">
          <span className="text-[14px] font-semibold text-ink">{title}</span>
          <span className="text-[13px] leading-normal text-body">{body}</span>
        </span>
      </label>
      {checked && children}
    </div>
  )
}

/** The owner pastes the Fly.io access key once; the server checks it and keeps it. */
function ConnectFly({ onConnected }: { onConnected: (org: string | null) => void }) {
  const t = useT().studio.publish.place
  const [accessToken, setAccessToken] = useState('')
  const [org, setOrg] = useState('')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)

  async function connect() {
    setBusy(true)
    setError(null)
    try {
      await connectFlyAccount(accessToken, org)
      setAccessToken('')
      onConnected(org.trim() || null)
    } catch (failure) {
      setError(plainErrorMessage(failure))
    } finally {
      setBusy(false)
    }
  }

  return (
    <div className="flex flex-col gap-3">
      <span className="text-[13px] leading-normal text-body">{t.flyOwnerSteps}</span>
      <a href={flyTokensPage} target="_blank" rel="noreferrer" className="inline-flex w-fit items-center gap-1 text-[13px] font-semibold text-brand hover:underline">
        {t.flyOpenTokens}
        <Icon name="arrowRight" size={13} />
      </a>
      <TextField label={t.flyKeyLabel} type="password" value={accessToken} onChange={setAccessToken} />
      <TextField label={t.flyOrgLabel} value={org} onChange={setOrg} />
      {error && (
        <p role="alert" className="m-0 text-[13px] text-danger">
          {error}
        </p>
      )}
      <div>
        <Button size="sm" onClick={() => void connect()} disabled={busy || accessToken.trim().length === 0}>
          {busy ? t.flyConnecting : t.flyConnect}
        </Button>
      </div>
    </div>
  )
}

/** The owner pastes the service account key file once; the server checks it with Google and keeps it. */
function ConnectGoogle({ onConnected }: { onConnected: () => void }) {
  const t = useT().studio.publish.place
  const [keyFile, setKeyFile] = useState('')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)

  async function connect() {
    setBusy(true)
    setError(null)
    try {
      await connectGoogleServiceAccount(keyFile)
      setKeyFile('')
      onConnected()
    } catch (failure) {
      setError(plainErrorMessage(failure))
    } finally {
      setBusy(false)
    }
  }

  return (
    <div className="flex flex-col gap-3">
      <span className="text-[13px] leading-normal text-body">{t.googleOwnerSteps}</span>
      <a href="https://console.cloud.google.com/iam-admin/serviceaccounts" target="_blank" rel="noreferrer" className="inline-flex w-fit items-center gap-1 text-[13px] font-semibold text-brand hover:underline">
        {t.googleOpenConsole}
        <Icon name="arrowRight" size={13} />
      </a>
      <label className="flex flex-col gap-1.5 text-[13px] font-medium text-ink-2">
        {t.googleKeyLabel}
        <textarea value={keyFile} onChange={(event) => setKeyFile(event.target.value)} rows={4} spellCheck={false} autoComplete="off" className="box-border w-full rounded-[9px] border border-line-strong bg-surface px-3 py-2 font-mono text-[12px] text-ink outline-none focus:border-ink" />
      </label>
      {error && (
        <p role="alert" className="m-0 text-[13px] text-danger">
          {error}
        </p>
      )}
      <div>
        <Button size="sm" onClick={() => void connect()} disabled={busy || keyFile.trim().length === 0}>
          {busy ? t.flyConnecting : t.googleConnect}
        </Button>
      </div>
    </div>
  )
}

/** The chatbot's Telegram and Slack tokens: saved here, copied to the always-on copy, never shown again. */
function ChatApps({ agentId, status, onChange }: { agentId: string; status: ChatAppsStatus; onChange: (status: ChatAppsStatus) => void }) {
  const t = useT().studio.publish.place
  const [telegramToken, setTelegramToken] = useState('')
  const [slackBotToken, setSlackBotToken] = useState('')
  const [slackAppToken, setSlackAppToken] = useState('')
  const [busy, setBusy] = useState<'telegram' | 'slack' | null>(null)
  const [error, setError] = useState<string | null>(null)

  async function run(app: 'telegram' | 'slack', action: () => Promise<ChatAppsStatus>) {
    setBusy(app)
    setError(null)
    try {
      onChange(await action())
      if (app === 'telegram') setTelegramToken('')
      else {
        setSlackBotToken('')
        setSlackAppToken('')
      }
    } catch (failure) {
      setError(plainErrorMessage(failure))
    } finally {
      setBusy(null)
    }
  }

  return (
    <div className="flex flex-col gap-3 rounded-[12px] border border-line bg-subtle p-3">
      <h4 className="m-0 text-[13px] font-semibold text-ink">{t.chatAppsTitle}</h4>
      <span className="text-[13px] leading-normal text-body">{t.chatAppsBody}</span>
      {status.telegram ? (
        <div className="flex flex-wrap items-center gap-2">
          <Icon name="check" size={15} className="text-ok" />
          <span className="text-[13px]">{t.telegramSaved}</span>
          <Button size="sm" variant="ghost" onClick={() => void run('telegram', () => forgetOnlineChatApp(agentId, 'telegram'))} disabled={busy !== null}>
            {t.remove}
          </Button>
        </div>
      ) : (
        <div className="flex flex-col gap-2">
          <TextField label={t.telegramLabel} hint={t.telegramHint} type="password" value={telegramToken} onChange={setTelegramToken} />
          <div>
            <Button size="sm" variant="secondary" onClick={() => void run('telegram', () => saveOnlineChatApps(agentId, { telegramToken }))} disabled={busy !== null || telegramToken.trim().length === 0}>
              {busy === 'telegram' ? t.saving : t.save}
            </Button>
          </div>
        </div>
      )}
      {status.slack ? (
        <div className="flex flex-wrap items-center gap-2">
          <Icon name="check" size={15} className="text-ok" />
          <span className="text-[13px]">{t.slackSaved}</span>
          <Button size="sm" variant="ghost" onClick={() => void run('slack', () => forgetOnlineChatApp(agentId, 'slack'))} disabled={busy !== null}>
            {t.remove}
          </Button>
        </div>
      ) : (
        <div className="flex flex-col gap-2">
          <TextField label={t.slackBotLabel} type="password" value={slackBotToken} onChange={setSlackBotToken} />
          <TextField label={t.slackAppLabel} hint={t.slackHint} type="password" value={slackAppToken} onChange={setSlackAppToken} />
          <div>
            <Button size="sm" variant="secondary" onClick={() => void run('slack', () => saveOnlineChatApps(agentId, { slackBotToken, slackAppToken }))} disabled={busy !== null || slackBotToken.trim().length === 0 || slackAppToken.trim().length === 0}>
              {busy === 'slack' ? t.saving : t.save}
            </Button>
          </div>
        </div>
      )}
      {error && (
        <p role="alert" className="m-0 text-[13px] text-danger">
          {error}
        </p>
      )}
    </div>
  )
}

interface PublishPlaceStepProps {
  agentId: string
  info: StudioPublishInfo
  place: StudioPlace
  onPlace: (place: StudioPlace) => void
  style: AlwaysOnStyle
  onStyle: (style: AlwaysOnStyle) => void
  target: AlwaysOnTarget
  onTarget: (target: AlwaysOnTarget) => void
  cloudPlace: CloudPlace | null
  onCloudPlace: (place: CloudPlace | null) => void
  /** Whether the agent is a chatbot: only a chatbot has chat apps. */
  isChatbot: boolean
  chatApps: ChatAppsStatus
  onChatApps: (status: ChatAppsStatus) => void
  /** The key was saved during this visit (the server's answer is read once). */
  flyConnectedNow: boolean
  onFlyConnected: (org: string | null) => void
  googleConnectedNow: boolean
  onGoogleConnected: () => void
  onContinue: () => void
  onBack: () => void
}

/** Card 2 of Publish as API, "Where": answers when called (AWS Lambda) or always on (a cloud account of the team, or a machine of its own). */
export function PublishPlaceStep(props: PublishPlaceStepProps) {
  const { agentId, info, place, onPlace, style, onStyle, target, onTarget, cloudPlace, onCloudPlace, isChatbot, chatApps, onChatApps, flyConnectedNow, onFlyConnected, googleConnectedNow, onGoogleConnected, onContinue, onBack } = props
  const t = useT().studio.publish
  const words = t.place
  const [changingKey, setChangingKey] = useState(false)
  const flyConnected = info.alwaysOn.fly.connected || flyConnectedNow
  const googleConnected = info.alwaysOn.googleCloud.connected || googleConnectedNow
  const isOwn = target === 'own_server'
  const keepsRunning = chatApps.telegram || chatApps.slack || style === 'always_on'
  const blocked = alwaysOnBlockedReason(place, target, info, { fly: flyConnectedNow, googleCloud: googleConnectedNow }, cloudPlace, { fly: t.flyNotConnectedReason, google: t.googleNotConnectedReason })
  const minutes = Math.max(1, Math.round(info.maxRequestSeconds / 60))
  const connectedLine = (text: string) => (
    <div className="flex flex-wrap items-center gap-2">
      <Icon name="check" size={15} className="text-ok" />
      <span className="text-[13px]">{text}</span>
      {info.alwaysOn.canConnect && (
        <Button size="sm" variant="ghost" onClick={() => setChangingKey(true)}>
          {target === 'fly' ? words.flyChangeKey : words.googleChangeKey}
        </Button>
      )}
    </div>
  )
  const askOwner = (text: string) => (
    <p className="m-0 text-[13px] leading-normal text-body">
      {text} {words.flyAskOwner}
    </p>
  )

  return (
    <section aria-label={words.title} className="flex flex-col gap-4">
      <h2 className="m-0 text-[20px] font-semibold tracking-[-0.2px]">{words.title}</h2>
      <div className="flex flex-col gap-3">
        <PlaceOption checked={place === 'on_demand'} title={words.onDemandTitle} body={words.onDemandBody(minutes)} onSelect={() => onPlace('on_demand')} />
        <PlaceOption checked={place === 'always_on'} title={words.alwaysOnTitle} body={words.alwaysOnBody} onSelect={() => onPlace('always_on')}>
          <fieldset className="m-0 flex flex-col gap-2 border-0 p-0">
            <legend className="mb-1 p-0 text-[13px] font-semibold text-ink">{words.targetTitle}</legend>
            {(
              [
                ['fly', words.targetFly, words.targetFlyDetail],
                ['google_cloud', words.targetGoogle, words.targetGoogleDetail],
                ['own_server', words.targetOwn, words.targetOwnDetail],
              ] as const
            ).map(([value, title, detail]) => (
              <label key={value} className="flex cursor-pointer items-start gap-2">
                <input type="radio" name="studio-always-on-target" checked={target === value} onChange={() => { setChangingKey(false); onTarget(value) }} className="mt-1 accent-ink" />
                <span className="flex flex-col">
                  <span className="text-[13px] font-medium">{title}</span>
                  <span className="text-[12px] text-muted">{detail}</span>
                </span>
              </label>
            ))}
          </fieldset>
          {target === 'fly' &&
            (flyConnected && !changingKey ? (
              connectedLine(words.flyConnected(info.alwaysOn.fly.org))
            ) : info.alwaysOn.canConnect ? (
              <ConnectFly
                onConnected={(org) => {
                  setChangingKey(false)
                  onFlyConnected(org)
                }}
              />
            ) : (
              askOwner(words.flyNotConnected)
            ))}
          {target === 'google_cloud' &&
            (googleConnected && !changingKey ? (
              <>
                {connectedLine(words.googleConnected(info.alwaysOn.googleCloud.summary))}
                <GoogleCloudPlacePicker current={null} isLocked={false} onChange={onCloudPlace} />
              </>
            ) : info.alwaysOn.canConnect ? (
              <ConnectGoogle
                onConnected={() => {
                  setChangingKey(false)
                  onGoogleConnected()
                }}
              />
            ) : (
              askOwner(words.googleNotConnected)
            ))}
          {!isOwn && (target === 'fly' ? flyConnected : googleConnected) && (
            <>
              <fieldset className="m-0 flex flex-col gap-2 border-0 p-0">
                <legend className="mb-1 p-0 text-[13px] font-semibold text-ink">{words.runStyle}</legend>
                <label className="flex cursor-pointer items-start gap-2">
                  <input type="radio" name="studio-run-style" checked={keepsRunning} onChange={() => onStyle('always_on')} className="mt-1 accent-ink" />
                  <span className="flex flex-col">
                    <span className="text-[13px] font-medium">{words.runAlways}</span>
                    <span className="text-[12px] text-muted">{words.runAlwaysDetail}</span>
                  </span>
                </label>
                <label className="flex cursor-pointer items-start gap-2">
                  <input type="radio" name="studio-run-style" checked={!keepsRunning} disabled={chatApps.telegram || chatApps.slack} onChange={() => onStyle('scale_to_zero')} className="mt-1 accent-ink" />
                  <span className="flex flex-col">
                    <span className="text-[13px] font-medium">{words.runSleeps}</span>
                    <span className="text-[12px] text-muted">{words.runSleepsDetail}</span>
                  </span>
                </label>
              </fieldset>
              {isChatbot && <ChatApps agentId={agentId} status={chatApps} onChange={onChatApps} />}
            </>
          )}
        </PlaceOption>
      </div>
      {blocked && (
        <p role="status" className="m-0 rounded-[12px] border border-line bg-subtle px-4 py-3 text-[13px] leading-normal text-ink-2">
          {blocked}
        </p>
      )}
      <div className="flex flex-wrap gap-2">
        <Button onClick={onContinue} disabled={blocked !== null}>
          {place === 'always_on' && isOwn ? words.ownContinue : words.continue}
        </Button>
        <Button variant="ghost" onClick={onBack}>
          {t.back}
        </Button>
      </div>
    </section>
  )
}
