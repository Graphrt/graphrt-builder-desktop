import { useEffect, useRef, type ReactNode } from 'react'

/** Text inputs inside the AI model popups, the same as the other Connect popups. */
export const dialogInputClassNames = 'box-border h-10 w-full rounded-[9px] border border-line-strong bg-surface px-3 text-[14px] text-ink outline-none focus:border-ink'

/** Multi-line inputs (deployment and model names), one name per line. */
export const dialogTextAreaClassNames =
  'box-border w-full rounded-[9px] border border-line-strong bg-surface px-3 py-2 font-mono text-[13px] text-ink outline-none focus:border-ink'

/** One labelled field of an AI model popup: the label above, an optional hint below. */
export function DialogField({ label, hint, children }: { label: string; hint?: string; children: ReactNode }) {
  return (
    <label className="flex flex-col gap-1.5 text-[13px] font-medium text-ink-2">
      {label}
      {children}
      {hint && <span className="text-[12px] font-normal leading-normal text-muted">{hint}</span>}
    </label>
  )
}

/** What went wrong with "Check and connect" or "Save key", inside the popup, scrolled into view in a tall one. */
export function DialogError({ problems }: { problems: string[] }) {
  const listRef = useRef<HTMLUListElement>(null)
  const problemsKey = problems.join('\n')
  useEffect(() => {
    // Optional call: jsdom has no scrollIntoView.
    listRef.current?.scrollIntoView?.({ block: 'nearest' })
  }, [problemsKey])
  return (
    <ul ref={listRef} role="alert" className="m-0 flex list-none flex-col gap-1 rounded-[10px] border border-danger-line bg-danger-tint px-3 py-2 text-[13px] leading-normal text-danger-deep">
      {problems.map((problem) => (
        <li key={problem}>{problem}</li>
      ))}
    </ul>
  )
}
