import type { RecorderView } from '@/api/browserRecorderTypes'
import { Badge, Button, Icon, Spinner, StatusDot } from '@/components/ui'
import { useT } from '@/i18n'
import { Notice } from './Notice'

/**
 * Step 2: the live panel. The browser window is where the task is done; this lists each step as it
 * is seen, and has the buttons the window cannot have (nothing is put on the page being recorded).
 */
export function RecordingStep({
  view,
  busy,
  finishing,
  failure,
  onPause,
  onResume,
  onSensitive,
  onFinish,
  onDiscard,
}: {
  view: RecorderView
  busy: boolean
  finishing: boolean
  failure: string | null
  onPause: () => void
  onResume: () => void
  onSensitive: (n: number, sensitive: boolean) => void
  onFinish: () => void
  onDiscard: () => void
}) {
  const t = useT().browserRecorder
  const paused = view.phase === 'paused'
  const ended = view.phase === 'ended'
  const minutes = Math.floor(view.elapsedSeconds / 60)
  return (
    <section className="flex flex-col gap-4" aria-labelledby="recording-title">
      <header className="flex flex-wrap items-center justify-between gap-3">
        <h2 id="recording-title" className="m-0 text-[20px] font-semibold tracking-[-0.2px]">
          {ended ? t.endedTitle : t.recordingTitle}
        </h2>
        <span className="flex items-center gap-2 text-[13px] text-body">
          <Badge tone={ended ? 'neutral' : paused ? 'amber' : 'danger'}>
            <StatusDot tone={ended ? 'paused' : paused ? 'amber' : 'danger'} />
            {paused ? t.badgePaused : t.badgeRecording}
          </Badge>
          <span>{t.elapsed(minutes, view.elapsedSeconds % 60)}</span>
        </span>
      </header>
      {ended ? <Notice tone="info" role="status">{view.stopReason?.includes('closed') || !view.stopReason ? t.endedWindowClosed : t.endedLimit}</Notice> : <p className="m-0 text-body">{t.recordingHint}</p>}
      <Notice tone="info">{t.secretsNote}</Notice>
      <ol aria-label={t.liveStepsLabel} className="m-0 flex list-none flex-col gap-1.5 p-0">
        {view.steps.length === 0 && <li className="rounded-[10px] border border-dashed border-line p-3 text-body">{t.noSteps}</li>}
        {view.steps.map((step) => (
          <li key={step.n} className="flex flex-wrap items-center gap-2 rounded-[10px] border border-line bg-surface px-3 py-2">
            <span className="w-6 shrink-0 text-[12px] font-semibold text-muted">{step.n}</span>
            <span className="min-w-0 flex-1 break-words text-[14px] text-ink">{step.description}</span>
            {step.paused && <Badge tone="amber">{t.donePausedBadge}</Badge>}
            {step.sensitive && <Badge tone="brand">{t.sensitiveMarked}</Badge>}
            {step.op === 'type' && !ended && (
              <Button size="sm" variant="ghost" disabled={busy} onClick={() => onSensitive(step.n, !step.sensitive)}>
                {step.sensitive ? t.unmarkSensitive : t.markSensitive}
              </Button>
            )}
          </li>
        ))}
      </ol>
      {view.warnings.length > 0 && (
        <details className="text-[13px] text-body">
          <summary className="cursor-pointer font-semibold text-ink-2">{t.liveWarningsTitle}</summary>
          <ul className="mt-2 mb-0 flex flex-col gap-1 pl-5">
            {view.warnings.map((warning) => (
              <li key={warning}>{warning}</li>
            ))}
          </ul>
        </details>
      )}
      {paused && <Notice tone="warn">{t.resumedNote}</Notice>}
      {!ended && !paused && <p className="m-0 text-[12px] text-muted">{t.pauseNote}</p>}
      {failure && <Notice tone="error">{failure}</Notice>}
      <div className="flex flex-wrap items-center gap-2">
        <Button onClick={onFinish} disabled={busy || finishing}>
          {finishing ? <Spinner /> : <Icon name="check" size={16} />}
          {finishing ? t.finishing : t.finish}
        </Button>
        {!ended && (
          <Button variant="secondary" onClick={paused ? onResume : onPause} disabled={busy || finishing}>
            <Icon name={paused ? 'play' : 'pause'} size={16} />
            {paused ? t.resume : t.pause}
          </Button>
        )}
        <Button variant="ghost" onClick={onDiscard} disabled={finishing}>
          {t.discard}
        </Button>
      </div>
    </section>
  )
}
