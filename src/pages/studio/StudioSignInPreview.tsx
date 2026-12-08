import type { CSSProperties } from 'react'
import { useT } from '@/i18n'

/** A short dashed line between two steps; the dash runs downward (see `.signin-flow` in index.css). */
function Connector() {
  return (
    <svg width="2" height="30" viewBox="0 0 2 30" aria-hidden="true" className="ml-[35px] block">
      <line x1="1" y1="0" x2="1" y2="30" stroke="var(--color-line-strong)" strokeWidth="2" />
      <line x1="1" y1="0" x2="1" y2="30" stroke="var(--color-teal)" strokeWidth="2" strokeLinecap="round" className="signin-flow" />
    </svg>
  )
}

/**
 * A product preview for the sign-in page: an example agent (answering customer email) as connected steps that
 * light up one by one, with two small status cards that appear in turn. It is only decoration, so it is one
 * labelled image for a screen reader. The dotted background and all motion are CSS (`index.css`).
 */
export function StudioSignInPreview({ className }: { className?: string }) {
  const t = useT().studio.signInPreview
  return (
    <div role="img" aria-label={t.label} className={`relative flex items-center justify-center overflow-hidden ${className ?? ''}`}>
      <div aria-hidden="true" className="signin-grid absolute inset-0" />
      <div aria-hidden="true" className="relative w-full max-w-[640px] px-4 py-12 sm:px-6">
        <div className="signin-rise rounded-2xl border border-line bg-surface p-5 shadow-sm sm:p-8" style={{ '--d': 3 } as CSSProperties}>
          <div className="mb-6 flex items-center justify-between gap-3">
            <p className="m-0 text-[15px] font-semibold text-ink">{t.label}</p>
            <span className="inline-flex shrink-0 items-center gap-2 rounded-full bg-chip px-2.5 py-1 text-[12px] font-medium text-ink-2">
              <span className="signin-pulse h-2 w-2 rounded-full bg-teal" />
              {t.running}
            </span>
          </div>
          <ol className="m-0 flex list-none flex-col p-0">
            {t.steps.map((step, index) => (
              <li key={step.title} className="m-0">
                {index > 0 && <Connector />}
                <div className="signin-node flex items-center gap-3 rounded-xl border border-line bg-surface px-5 py-4" style={{ '--i': index } as CSSProperties}>
                  <span
                    className="signin-badge flex h-8 w-8 shrink-0 items-center justify-center rounded-full border border-line-strong bg-subtle text-[12px] font-semibold text-muted"
                    style={{ '--i': index } as CSSProperties}
                  >
                    {index + 1}
                  </span>
                  <span className="flex min-w-0 flex-col">
                    <span className="text-[15px] font-semibold text-ink">{step.title}</span>
                    <span className="text-[14px] text-muted">{step.detail}</span>
                  </span>
                </div>
              </li>
            ))}
          </ol>
        </div>
        <p className="signin-rise m-0 mt-4 text-center text-[12px] text-muted" style={{ '--d': 8 } as CSSProperties}>
          {t.note}
        </p>
        <div
          className="signin-float absolute top-0 -right-10 hidden items-center gap-2 rounded-xl border border-line bg-surface px-3.5 py-2.5 text-[13px] font-medium text-ink shadow-sm lg:flex"
          style={{ '--d': 2 } as CSSProperties}
        >
          <span className="h-2 w-2 rounded-full bg-teal" />
          {t.floatDone}
        </div>
        <div
          className="signin-float absolute bottom-6 -left-10 hidden items-center gap-2 rounded-xl border border-line bg-surface px-3.5 py-2.5 text-[13px] font-medium text-ink shadow-sm lg:flex"
          style={{ '--d': 8 } as CSSProperties}
        >
          <span className="h-2 w-2 rounded-full bg-amber" />
          {t.floatWait}
        </div>
      </div>
    </div>
  )
}
