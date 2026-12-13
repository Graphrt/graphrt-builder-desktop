import { useEffect, useState } from 'react'
import { getBrowserWatchSupport } from '@/api/browserRecorder'
import type { WatchSupport } from '@/api/browserRecorderTypes'
import type { FlowSummary } from '@/api/types'
import { messages } from '@/i18n'

const BROWSER_OPEN_STEP = 'browser-automation.open'

/** Whether the agent opens a page with the Browser automation plugin: only then a test can be watched. */
export function opensBrowserPage(flowSummary: FlowSummary | null): boolean {
  return flowSummary?.steps.some((step) => step.nodeType === BROWSER_OPEN_STEP) === true
}

/**
 * What the test form offers for watching: nothing for an agent that does not open a browser page (or when
 * this app cannot show a window), the choice when the plugin can, a note to update it when it is too old.
 */
export function useWatchChoice(flowSummary: FlowSummary | null): { support: WatchSupport; watch: boolean; setWatch: (watch: boolean) => void } {
  const [support, setSupport] = useState<WatchSupport>('unavailable')
  const [watch, setWatch] = useState(true)
  const relevant = opensBrowserPage(flowSummary)
  useEffect(() => {
    if (!relevant) return
    let cancelled = false
    getBrowserWatchSupport()
      .then((found) => !cancelled && setSupport(found))
      .catch((error: unknown) => console.warn('could not tell whether the test can be watched', error))
    return () => {
      cancelled = true
    }
  }, [relevant])
  return { support: relevant ? support : 'unavailable', watch: watch && support === 'ready', setWatch }
}

/** The checkbox of the test form: "Watch it in a browser window" (or why it cannot be). */
export function WatchChoice({ support, watch, onChange, disabled }: { support: WatchSupport; watch: boolean; onChange: (watch: boolean) => void; disabled: boolean }) {
  const t = messages().agentRun
  if (support === 'unavailable') return null
  if (support === 'needs_update') return <p className="m-0 text-[13px] text-amber-strong">{t.watchNeedsUpdate}</p>
  return (
    <label className="flex cursor-pointer items-start gap-2.5 text-[14px] text-ink">
      <input type="checkbox" className="mt-1 size-[16px] cursor-pointer accent-ink" checked={watch} disabled={disabled} onChange={(event) => onChange(event.target.checked)} />
      <span className="flex flex-col gap-0.5">
        {t.watchTheBrowser}
        <span className="text-[12px] text-muted">
          {t.watchTheBrowserHint} {t.watchNoScreen}
        </span>
      </span>
    </label>
  )
}
