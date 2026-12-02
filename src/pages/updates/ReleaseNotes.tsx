import { Fragment, useMemo, useState, type ReactNode } from 'react'
import { openReleaseNotesLink, type AvailableUpdate } from '@/api/updates'
import { messages, useT } from '@/i18n'
import { describeError } from '@/lib/agentDisplay'
import { isSafeNotesLink, parseReleaseNotes, type NotesBlock, type NotesInline, type NotesListItem } from './releaseNotesMarkdown'

/** Opens in the browser (never in the app's window); an unsafe target is plain text. */
function NotesLink({ url, children, onOpenError }: { url: string; children: ReactNode; onOpenError: (message: string) => void }) {
  if (!isSafeNotesLink(url)) return <>{children}</>
  return (
    <a
      href={url}
      title={url}
      rel="noreferrer noopener"
      className="font-medium text-ink underline decoration-line-strong underline-offset-2 hover:decoration-ink"
      onClick={(event) => {
        event.preventDefault()
        openReleaseNotesLink(url).catch((openError: unknown) => onOpenError(messages().visuals.couldNotOpenLink(describeError(openError))))
      }}
      onAuxClick={(event) => event.preventDefault()}
    >
      {children}
    </a>
  )
}

function Inline({ pieces, onOpenError }: { pieces: NotesInline[]; onOpenError: (message: string) => void }) {
  return (
    <>
      {pieces.map((piece, index) => {
        switch (piece.kind) {
          case 'text':
            return <Fragment key={index}>{piece.text}</Fragment>
          case 'strong':
            return (
              <strong key={index} className="font-semibold text-ink">
                <Inline pieces={piece.children} onOpenError={onOpenError} />
              </strong>
            )
          case 'emphasis':
            return (
              <em key={index}>
                <Inline pieces={piece.children} onOpenError={onOpenError} />
              </em>
            )
          case 'code':
            return (
              <code key={index} className="rounded bg-subtle px-1 py-px font-mono text-[12px] text-ink">
                {piece.text}
              </code>
            )
          case 'link':
            return (
              <NotesLink key={index} url={piece.url} onOpenError={onOpenError}>
                <Inline pieces={piece.children} onOpenError={onOpenError} />
              </NotesLink>
            )
        }
      })}
    </>
  )
}

function NotesList({ ordered, start, items, onOpenError }: { ordered: boolean; start: number; items: NotesListItem[]; onOpenError: (message: string) => void }) {
  const children = items.map((item, index) => (
    <li key={index} className="pl-1">
      <Inline pieces={item.content} onOpenError={onOpenError} />
      {item.children.length > 0 && <NotesList ordered={false} start={1} items={item.children} onOpenError={onOpenError} />}
    </li>
  ))
  const listClassNames = 'm-0 mt-1 flex flex-col gap-1.5 pl-5'
  return ordered ? (
    <ol start={start} className={`${listClassNames} list-decimal`}>
      {children}
    </ol>
  ) : (
    <ul className={`${listClassNames} list-disc`}>{children}</ul>
  )
}

/** `#` and `##` read as titles; `###` (Added, Changed, Fixed in the CHANGELOG) as small section labels. */
const headingClassNames: Record<number, string> = {
  1: 'text-[15px] text-ink',
  2: 'text-[14px] text-ink',
}
const sectionLabelClassNames = 'text-[12px] uppercase tracking-[0.05em] text-muted'

function Block({ block, onOpenError }: { block: NotesBlock; onOpenError: (message: string) => void }) {
  switch (block.kind) {
    case 'heading':
      return (
        <p role="heading" aria-level={Math.min(6, block.level + 3)} className={`m-0 mt-2 font-semibold first:mt-0 ${headingClassNames[block.level] ?? sectionLabelClassNames}`}>
          <Inline pieces={block.content} onOpenError={onOpenError} />
        </p>
      )
    case 'paragraph':
      return (
        <p className="m-0">
          <Inline pieces={block.content} onOpenError={onOpenError} />
        </p>
      )
    case 'list':
      return <NotesList ordered={block.ordered} start={block.start} items={block.items} onOpenError={onOpenError} />
    case 'code':
      return <pre className="m-0 overflow-x-auto rounded-lg bg-subtle p-2 font-mono text-[12px] text-ink">{block.text}</pre>
  }
}

/**
 * "What's new in X": the release notes rendered from their Markdown (headings, lists, bold,
 * code, links; never HTML), in a box that scrolls when they are long. Links open in the browser.
 */
export function ReleaseNotes({ update }: { update: AvailableUpdate }) {
  const t = useT().settings
  const [openError, setOpenError] = useState<string | null>(null)
  const blocks = useMemo(() => (update.releaseNotes ? parseReleaseNotes(update.releaseNotes) : []), [update.releaseNotes])
  if (blocks.length === 0) return null
  return (
    <details className="text-[13px] text-body">
      <summary className="cursor-pointer font-medium text-ink">{t.whatsNew(update.version)}</summary>
      <div
        role="region"
        aria-label={t.whatsNew(update.version)}
        tabIndex={0}
        className="mt-2 flex max-h-80 flex-col gap-2 overflow-y-auto rounded-[10px] border border-line bg-canvas p-3 leading-[1.55] break-words"
      >
        {blocks.map((block, index) => (
          <Block key={index} block={block} onOpenError={setOpenError} />
        ))}
      </div>
      {openError && (
        <p role="alert" className="m-0 mt-1.5 text-[12px] text-danger">
          {openError}
        </p>
      )}
    </details>
  )
}
