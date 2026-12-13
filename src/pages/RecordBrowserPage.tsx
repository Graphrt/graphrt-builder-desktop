import { useCallback, useEffect, useRef, useState } from 'react'
import { Link } from 'react-router-dom'
import {
  beginBrowserRecording,
  cancelBrowserRecording,
  canRecordBrowser,
  findBrowserRecorderPlugin,
  browserAutomationPlugin,
  getBrowserWatchSupport,
  finishBrowserLogin,
  getBrowserRecording,
  markBrowserStepSensitive,
  pauseBrowserRecording,
  resumeBrowserRecording,
  saveBrowserRecording,
  stopBrowserRecording,
} from '@/api/browserRecorder'
import { getPluginBrowserStatus } from '@/api/plugins'
import type { BeginRecordingRequest, Draft, LoginCheck, RecorderView } from '@/api/browserRecorderTypes'
import type { Agent } from '@/api/types'
import { AppShell, PageFrame, PageTitleBlock } from '@/components/layout'
import { Card, Icon, LinkButton } from '@/components/ui'
import { notifyAgentsChanged } from '@/hooks/useAgents'
import { useT } from '@/i18n'
import { describeError } from '@/lib/agentDisplay'
import { agentPath, builderTabParam, pluginDetailPath } from '@/routes'
import { LoginStep } from './record-browser/LoginStep'
import { Notice } from './record-browser/Notice'
import { RecorderPluginSetup } from './record-browser/RecorderPluginSetup'
import { RecordStepper, type RecordStage } from './record-browser/RecordStepper'
import { RecordingStep } from './record-browser/RecordingStep'
import { ReviewStep, type ReviewChoices } from './record-browser/ReviewStep'
import { SetupStep } from './record-browser/SetupStep'

/** How often the live panel asks the recorder for the steps so far. */
const POLL_MS = 1000

type PluginState = { kind: 'checking' } | { kind: 'missing' } | { kind: 'untrusted' } | { kind: 'browser' } | { kind: 'outdated' } | { kind: 'broken'; reason: string } | { kind: 'ready' }

/**
 * New agent › Record a browser task. Three steps: say where (page, sites, login), do the task in a
 * browser window while the steps appear here, then check them and save an agent. The recording
 * itself is the `browser-automation` plugin's; see `src-tauri/src/browser_recorder`.
 */
export function RecordBrowserPage() {
  const t = useT().browserRecorder
  const desktop = canRecordBrowser()
  const [plugin, setPlugin] = useState<PluginState>({ kind: 'checking' })
  const [stage, setStage] = useState<RecordStage>('setup')
  const [busy, setBusy] = useState(false)
  const [failure, setFailure] = useState<string | null>(null)
  const [pollFailure, setPollFailure] = useState<string | null>(null)
  const [view, setView] = useState<RecorderView | null>(null)
  const [loginCheck, setLoginCheck] = useState<Exclude<LoginCheck, 'recording'> | null>(null)
  const [finishing, setFinishing] = useState(false)
  const [draft, setDraft] = useState<Draft | null>(null)
  const [choices, setChoices] = useState<ReviewChoices | null>(null)
  const [saving, setSaving] = useState(false)
  const [agent, setAgent] = useState<Agent | null>(null)
  // A recording or login window is open: leaving the page closes it.
  const windowOpen = useRef(false)

  // What the plugin still needs (install, trust, its browser); the setup panel calls this again after each piece.
  const [setupNote, setSetupNote] = useState<string | null>(null)
  const checkId = useRef(0)
  const checkPlugin = useCallback(() => {
    const id = ++checkId.current
    const current = () => id === checkId.current
    findBrowserRecorderPlugin()
      .then(async (found) => {
        if (!current()) return
        if (!found) return setPlugin({ kind: 'missing' })
        if (found.loadError) return setPlugin({ kind: 'broken', reason: found.loadError })
        if (!found.trusted) return setPlugin({ kind: 'untrusted' })
        // Without its Chromium the plugin only answers "setup required": say so before a window is asked for.
        if ((await getPluginBrowserStatus(browserAutomationPlugin)) !== 'installed') return current() && setPlugin({ kind: 'browser' })
        // The app asks the backend, which knows which plugin versions have a real pause.
        const support = await getBrowserWatchSupport()
        if (current()) setPlugin(support === 'needs_update' ? { kind: 'outdated' } : { kind: 'ready' })
      })
      .catch((error: unknown) => current() && setPlugin({ kind: 'broken', reason: describeError(error) }))
  }, [])

  useEffect(() => {
    checkPlugin()
    return () => {
      checkId.current += 1
    }
  }, [checkPlugin])

  const setupChanged = useCallback(
    (note?: string) => {
      setSetupNote(note ?? null)
      checkPlugin()
    },
    [checkPlugin],
  )

  useEffect(
    () => () => {
      if (windowOpen.current) void cancelBrowserRecording().catch((error: unknown) => console.warn('could not close the recording', error))
    },
    [],
  )

  // The live panel: ask the recorder for the steps about once a second while a window is recording.
  useEffect(() => {
    if (stage !== 'recording' || view?.phase === 'ended') return
    let asking = false
    const timer = setInterval(() => {
      if (asking) return
      asking = true
      getBrowserRecording()
        .then((next) => {
          setView(next)
          setPollFailure(null)
        })
        .catch((error: unknown) => setPollFailure(t.pollFailed(describeError(error))))
        .finally(() => {
          asking = false
        })
    }, POLL_MS)
    return () => clearInterval(timer)
  }, [stage, view?.phase, t])

  const act = useCallback(
    async (action: () => Promise<RecorderView>) => {
      setBusy(true)
      setFailure(null)
      try {
        setView(await action())
      } catch (error) {
        setFailure(t.actionFailed(describeError(error)))
      } finally {
        setBusy(false)
      }
    },
    [t],
  )

  async function start(request: BeginRecordingRequest) {
    setBusy(true)
    setFailure(null)
    try {
      const began = await beginBrowserRecording(request)
      windowOpen.current = true
      setView(began)
      setLoginCheck(null)
      setStage(began.phase === 'logging_in' ? 'login' : 'recording')
    } catch (error) {
      setFailure(t.startFailed(describeError(error)))
    } finally {
      setBusy(false)
    }
  }

  async function loginDone() {
    setBusy(true)
    setFailure(null)
    try {
      const check = await finishBrowserLogin()
      if (check === 'recording') {
        setView(await getBrowserRecording())
        setStage('recording')
      } else {
        setLoginCheck(check)
      }
    } catch (error) {
      setFailure(t.loginFailed(describeError(error)))
    } finally {
      setBusy(false)
    }
  }

  async function discard() {
    setBusy(true)
    try {
      await cancelBrowserRecording()
    } catch (error) {
      console.warn('could not close the recording', error)
    }
    windowOpen.current = false
    setView(null)
    setFailure(null)
    setLoginCheck(null)
    setBusy(false)
    setStage('setup')
  }

  async function finish() {
    setFinishing(true)
    setFailure(null)
    try {
      const made = await stopBrowserRecording()
      windowOpen.current = false
      setDraft(made)
      setChoices({
        name: made.name,
        removed: new Set<string>(),
        secrets: new Set(made.review.inputs.filter((input) => input.secret).map((input) => input.name)),
        allowSites: made.domains.length > 0,
      })
      setStage('review')
    } catch (error) {
      setFailure(t.stopFailed(describeError(error)))
    } finally {
      setFinishing(false)
    }
  }

  async function save() {
    if (!draft || !choices) return
    setSaving(true)
    setFailure(null)
    try {
      const made = await saveBrowserRecording({
        yaml: draft.yaml,
        name: choices.name.trim(),
        removeSteps: [...choices.removed],
        secretInputs: [...choices.secrets],
        allowDomains: choices.allowSites ? draft.domains : [],
      })
      notifyAgentsChanged()
      setAgent(made)
      setStage('done')
    } catch (error) {
      setFailure(t.saveFailed(describeError(error)))
    } finally {
      setSaving(false)
    }
  }

  function recordAgain() {
    setDraft(null)
    setChoices(null)
    setView(null)
    setFailure(null)
    setStage('setup')
  }

  const ready = plugin.kind === 'ready' && desktop
  return (
    <AppShell agents={{ kind: 'list' }}>
      <PageFrame>
        <PageTitleBlock title={t.title} subtitle={t.subtitle} />
        <Card className="flex w-full max-w-[860px] min-w-0 flex-col gap-6 p-6 sm:p-8">
          <RecordStepper stage={stage} />
          {!desktop && <Notice tone="info">{t.desktopOnly}</Notice>}
          {desktop && plugin.kind === 'missing' && <RecorderPluginSetup need="install" onChanged={setupChanged} />}
          {desktop && plugin.kind === 'untrusted' && <RecorderPluginSetup need="trust" onChanged={setupChanged} />}
          {desktop && plugin.kind === 'browser' && (
            <>
              {setupNote && <Notice tone="error">{setupNote}</Notice>}
              <RecorderPluginSetup need="browser" onChanged={setupChanged} />
            </>
          )}
          {desktop && plugin.kind === 'outdated' && <PluginProblem text={t.pluginOutdated} to={pluginDetailPath('browser-automation')} label={t.openPlugin} />}
          {desktop && plugin.kind === 'broken' && <PluginProblem text={t.pluginBroken(plugin.reason)} to={pluginDetailPath('browser-automation')} label={t.openPlugin} />}
          {ready && stage === 'setup' && <SetupStep busy={busy} failure={failure} onStart={(request) => void start(request)} />}
          {ready && stage === 'login' && <LoginStep checking={busy} lastCheck={loginCheck} failure={failure} onDone={() => void loginDone()} onCancel={() => void discard()} />}
          {ready && stage === 'recording' && view && (
            <RecordingStep
              view={view}
              busy={busy}
              finishing={finishing}
              failure={failure ?? pollFailure}
              onPause={() => void act(pauseBrowserRecording)}
              onResume={() => void act(resumeBrowserRecording)}
              onSensitive={(n, sensitive) => void act(() => markBrowserStepSensitive(n, sensitive))}
              onFinish={() => void finish()}
              onDiscard={() => void discard()}
            />
          )}
          {ready && stage === 'review' && draft && choices && (
            <ReviewStep draft={draft} choices={choices} saving={saving} failure={failure} onChange={setChoices} onSave={() => void save()} onRecordAgain={recordAgain} />
          )}
          {stage === 'done' && agent && (
            <section role="status" className="flex items-start gap-3 rounded-xl border border-brand-line bg-brand-tint p-4">
              <span aria-hidden="true" className="flex size-8 shrink-0 items-center justify-center rounded-full bg-teal text-ink">
                <Icon name="check" size={16} strokeWidth={3} />
              </span>
              <div className="flex min-w-0 flex-col gap-2">
                <span className="text-[16px] font-semibold">{t.doneTitle(agent.name)}</span>
                <span className="text-body">{t.doneBody}</span>
                <span className="text-[13px] text-muted">{t.doneNote}</span>
                <div className="flex flex-wrap gap-2">
                  <LinkButton to={agentPath('testRun', agent.id)} className="!text-inverse">
                    {t.tryIt}
                    <Icon name="arrowRight" size={16} />
                  </LinkButton>
                  <LinkButton to={agentPath('builder', agent.id, { [builderTabParam]: 'nodes' })} variant="secondary">
                    {t.openSteps}
                  </LinkButton>
                </div>
              </div>
            </section>
          )}
        </Card>
      </PageFrame>
    </AppShell>
  )
}

function PluginProblem({ text, to, label }: { text: string; to: string; label: string }) {
  return (
    <div className="flex flex-col items-start gap-3">
      <Notice tone="warn">{text}</Notice>
      <Link to={to} className="text-[14px] font-semibold text-brand-strong">
        {label}
      </Link>
    </div>
  )
}
