import { useEffect, useState } from 'react'
import { getNotificationPreferences, sendTestNotification, setNotificationPreference } from '@/api/notifications'
import type { KindPreference, NotificationKind, NotificationPreferences } from '@/api/notificationTypes'
import { getHost } from '@/host'
import type { PushState } from '@/host'
import { useT } from '@/i18n'
import { describeError } from '@/lib/agentDisplay'
import { SettingsGroup, settingsButtonClassNames } from './SettingRows'

/** What "outside graphrt" is called on this host: the system's notification, or a browser push. */
function useOutsideColumnLabel(): string {
  const t = useT().notifications.settings
  return getHost().push ? t.columnWeb : t.columnDesktop
}

interface KindRowProps {
  preference: KindPreference
  outsideLabel: string
  onChange: (kind: NotificationKind, inbox: boolean, system: boolean) => void
  hasDivider: boolean
}

function KindRow({ preference, outsideLabel, onChange, hasDivider }: KindRowProps) {
  const t = useT().notifications
  const text = t.kinds[preference.kind]
  const checkboxClassNames = 'size-[18px] cursor-pointer accent-ink'
  return (
    <div className={`flex items-center justify-between gap-4 py-3.5 ${hasDivider ? 'border-b border-chip' : ''}`}>
      <span className="flex min-w-0 flex-col gap-0.5">
        <span className="font-medium">{text.title}</span>
        <span className="text-[13px] text-body">{text.hint}</span>
      </span>
      <span className="flex shrink-0 items-center gap-6">
        <input
          type="checkbox"
          aria-label={`${text.title}: ${t.settings.columnInApp}`}
          checked={preference.inbox}
          onChange={(event) => onChange(preference.kind, event.target.checked, preference.system)}
          className={checkboxClassNames}
        />
        <input
          type="checkbox"
          aria-label={`${text.title}: ${outsideLabel}`}
          checked={preference.system}
          onChange={(event) => onChange(preference.kind, preference.inbox, event.target.checked)}
          className={checkboxClassNames}
        />
      </span>
    </div>
  )
}

/** "Notifications on this browser": the one switch only Graphrt Studio has. */
function BrowserPushRow() {
  const t = useT().notifications.settings.push
  const push = getHost().push
  const [state, setState] = useState<PushState | null>(null)
  const [isWorking, setIsWorking] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)

  useEffect(() => {
    let isMounted = true
    void push?.state().then((current) => isMounted && setState(current))
    return () => {
      isMounted = false
    }
  }, [push])

  if (!push || state === null) return null

  async function change(action: 'enable' | 'disable'): Promise<void> {
    if (!push) return
    setIsWorking(true)
    setProblem(null)
    try {
      await push[action]()
    } catch (error) {
      setProblem(t.couldNotTurnOn(describeError(error)))
    } finally {
      setState(await push.state())
      setIsWorking(false)
    }
  }

  const explanation: Record<PushState, string> = {
    unsupported: t.unsupported,
    insecure: t.needsSecureConnection,
    server_off: t.serverOff,
    blocked: t.blocked,
    off: t.off,
    on: t.on,
  }
  const canChange = state === 'on' || state === 'off'
  return (
    <div className="flex items-center justify-between gap-4 border-b border-chip py-3.5">
      <span className="flex min-w-0 flex-col gap-0.5">
        <span className="font-medium">{t.title}</span>
        <span className="text-[13px] text-body">{explanation[state]}</span>
        {problem && (
          <span role="alert" className="text-[13px] text-danger">
            {problem}
          </span>
        )}
      </span>
      {canChange && (
        <button type="button" disabled={isWorking} onClick={() => void change(state === 'on' ? 'disable' : 'enable')} className={`${settingsButtonClassNames} h-9 shrink-0`}>
          {isWorking ? t.working : state === 'on' ? t.turnOff : t.turnOn}
        </button>
      )}
    </div>
  )
}

/**
 * Settings > Notifications: for every kind of notification, whether it lands in the bell and
 * whether it also reaches the person outside graphrt (a system notification on the desktop, a
 * browser push in Studio). Each change is saved at once.
 */
export function NotificationsPanel() {
  const t = useT().notifications.settings
  const outsideLabel = useOutsideColumnLabel()
  const [preferences, setPreferences] = useState<NotificationPreferences | null>(null)
  const [problem, setProblem] = useState<string | null>(null)
  const [testResult, setTestResult] = useState<string | null>(null)

  useEffect(() => {
    let isMounted = true
    getNotificationPreferences()
      .then((loaded) => isMounted && setPreferences(loaded))
      .catch((error: unknown) => isMounted && setProblem(describeError(error)))
    return () => {
      isMounted = false
    }
  }, [])

  async function change(kind: NotificationKind, inbox: boolean, system: boolean): Promise<void> {
    const previous = preferences
    setPreferences((current) => current && { kinds: current.kinds.map((entry) => (entry.kind === kind ? { kind, inbox, system } : entry)) })
    setProblem(null)
    try {
      setPreferences(await setNotificationPreference(kind, inbox, system))
    } catch (error) {
      setPreferences(previous)
      setProblem(t.couldNotSave(describeError(error)))
    }
  }

  async function sendTest(): Promise<void> {
    setTestResult(null)
    try {
      setTestResult((await sendTestNotification()) > 0 ? t.testSent : t.testNobody)
    } catch (error) {
      setTestResult(t.couldNotSave(describeError(error)))
    }
  }

  return (
    <SettingsGroup headingId="settings-notifications-heading" title={useT().settings.notifications}>
      <p className="m-0 pb-1 text-[13px] text-body">{t.intro}</p>
      <BrowserPushRow />
      {preferences === null && !problem && <p className="m-0 py-3 text-[13px] text-muted">…</p>}
      {preferences === null && problem && (
        <p role="alert" className="m-0 py-3 text-[13px] text-danger">
          {t.couldNotLoad}: {problem}
        </p>
      )}
      {preferences && (
        <>
          <div className="flex items-center justify-end gap-6 border-b border-chip py-2 text-[12px] font-medium text-muted" aria-hidden="true">
            <span className="w-[72px] text-center">{t.columnInApp}</span>
            <span className="w-[72px] text-center">{outsideLabel}</span>
          </div>
          {preferences.kinds.map((preference, index) => (
            <KindRow key={preference.kind} preference={preference} outsideLabel={outsideLabel} onChange={(kind, inbox, system) => void change(kind, inbox, system)} hasDivider={index < preferences.kinds.length - 1} />
          ))}
        </>
      )}
      {preferences && problem && (
        <p role="alert" className="m-0 pt-2 text-[13px] text-danger">
          {problem}
        </p>
      )}
      <div className="flex flex-wrap items-center gap-3 pt-3">
        <button type="button" onClick={() => void sendTest()} className={`${settingsButtonClassNames} h-9`}>
          {t.sendTest}
        </button>
        {testResult && (
          <span role="status" className="text-[13px] text-body">
            {testResult}
          </span>
        )}
      </div>
    </SettingsGroup>
  )
}
