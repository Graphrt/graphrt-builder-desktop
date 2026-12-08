import { Fragment, useEffect, useId, useRef, useState, type KeyboardEvent } from 'react'
import { createPortal } from 'react-dom'
import { Link } from 'react-router-dom'
import type { ProvenanceFact, RunProvenance } from '@/api/runProvenanceTypes'
import { joinClassNames } from '@/components/ui'
import { formatDateTime, formatNumber, useT } from '@/i18n'
import { agentPath, builderNodeParam, builderTabParam } from '@/routes'
import { splitAnswer, type AnswerSegment } from './figureSegments'

const CARD_WIDTH = 320
const CARD_MARGIN = 12
/** How long the card stays after the pointer leaves, so it can be reached and its query opened. */
const HOVER_CLOSE_MS = 180

interface CardPosition {
  top: number
  left: number
}

/** Puts the card under the figure, and inside the window. */
function positionCard(figure: HTMLElement): CardPosition {
  const rect = figure.getBoundingClientRect()
  const maxLeft = Math.max(CARD_MARGIN, window.innerWidth - CARD_WIDTH - CARD_MARGIN)
  return { top: rect.bottom + 6, left: Math.min(Math.max(CARD_MARGIN, rect.left), maxLeft) }
}

/** A fact's value the way a person reads it: "245,500,000 IDR". */
export function formatFactValue(fact: ProvenanceFact): string {
  const value = typeof fact.value === 'number' ? formatNumber(fact.value, { maximumFractionDigits: 4 }) : String(fact.value ?? '')
  return fact.unit ? `${value} ${fact.unit}` : value
}

function formatFactTime(at: string): string {
  const instant = new Date(at)
  return Number.isNaN(instant.getTime()) ? at : formatDateTime(instant)
}

function SourceRow({ label, children }: { label: string; children: string }) {
  return (
    <div className="flex flex-col gap-0.5">
      <dt className="text-[11px] text-muted">{label}</dt>
      <dd className="m-0 text-[13px] break-words text-ink">{children}</dd>
    </div>
  )
}

/**
 * One fact in plain words: from what data, which column and row, which query, and when. With the
 * agent's id, the step it was read in opens on the canvas.
 */
function FactSourceView({ fact, agentId }: { fact: ProvenanceFact; agentId: string | null }) {
  const t = useT().agentRun.figureSource
  const { source } = fact
  return (
    <div className="flex flex-col gap-2">
      <span className="text-[13px] font-semibold text-ink">{fact.label ?? fact.id}</span>
      <dl className="m-0 flex flex-col gap-2">
        <SourceRow label={t.value}>{formatFactValue(fact)}</SourceRow>
        {source.file && <SourceRow label={t.data}>{source.file}</SourceRow>}
        {source.node && <SourceRow label={t.step}>{source.node}</SourceRow>}
        {source.column && <SourceRow label={t.column}>{source.column}</SourceRow>}
        {source.row && <SourceRow label={t.row}>{source.row}</SourceRow>}
        {source.at && <SourceRow label={t.taken}>{formatFactTime(source.at)}</SourceRow>}
      </dl>
      {agentId && source.node && (
        <Link to={agentPath('builder', agentId, { [builderTabParam]: 'nodes', [builderNodeParam]: source.node })} className="self-start text-[13px] font-medium">
          {t.openOnCanvas}
        </Link>
      )}
      {source.query && (
        <details className="text-[12px]">
          <summary className="cursor-pointer text-brand-strong">{t.showTheQuery}</summary>
          <code className="mt-1 block rounded-md bg-subtle px-2 py-1.5 font-mono text-[12px] break-words whitespace-pre-wrap text-ink">{source.query}</code>
        </details>
      )}
    </div>
  )
}

interface FigureProps {
  segment: Exclude<AnswerSegment, { kind: 'text' }>
  facts: ProvenanceFact[]
  /** The agent whose canvas the source card links to; null shows no link. */
  agentId: string | null
}

/** A figure of the answer: underlined, and its source opens on hover, focus or click. */
function Figure({ segment, facts, agentId }: FigureProps) {
  const t = useT().agentRun.figureSource
  const isSourced = segment.kind === 'sourced'
  const [isHovered, setIsHovered] = useState(false)
  const [isPinned, setIsPinned] = useState(false)
  const [position, setPosition] = useState<CardPosition | null>(null)
  const buttonRef = useRef<HTMLButtonElement>(null)
  const cardRef = useRef<HTMLDivElement>(null)
  const closeTimer = useRef<ReturnType<typeof setTimeout> | null>(null)
  /** Escape gives the focus back to the figure; that must not open the card again. */
  const isReturningFocus = useRef(false)
  const cardId = useId()
  const isOpen = isHovered || isPinned
  const sourceFacts = segment.kind === 'sourced' ? facts.filter((fact) => segment.factIds.includes(fact.id)) : []

  useEffect(() => {
    if (!isOpen) return
    const reposition = () => buttonRef.current && setPosition(positionCard(buttonRef.current))
    reposition()
    const closeOnOutsideClick = (event: MouseEvent) => {
      const target = event.target as Node
      if (cardRef.current?.contains(target) || buttonRef.current?.contains(target)) return
      setIsPinned(false)
      setIsHovered(false)
    }
    document.addEventListener('mousedown', closeOnOutsideClick)
    window.addEventListener('resize', reposition)
    window.addEventListener('scroll', reposition, true)
    return () => {
      document.removeEventListener('mousedown', closeOnOutsideClick)
      window.removeEventListener('resize', reposition)
      window.removeEventListener('scroll', reposition, true)
    }
  }, [isOpen])

  useEffect(
    () => () => {
      if (closeTimer.current) clearTimeout(closeTimer.current)
    },
    [],
  )

  function hover(isOver: boolean): void {
    if (closeTimer.current) clearTimeout(closeTimer.current)
    if (isOver) setIsHovered(true)
    else closeTimer.current = setTimeout(() => setIsHovered(false), HOVER_CLOSE_MS)
  }

  function onKeyDown(event: KeyboardEvent): void {
    if (event.key !== 'Escape') return
    setIsPinned(false)
    setIsHovered(false)
    isReturningFocus.current = true
    buttonRef.current?.focus()
    isReturningFocus.current = false
  }

  return (
    <>
      <button
        ref={buttonRef}
        type="button"
        aria-expanded={isOpen}
        aria-controls={isOpen ? cardId : undefined}
        aria-label={isSourced ? t.sourcedFigure(segment.text) : t.unsourcedFigure(segment.text)}
        onClick={() => setIsPinned((pinned) => !pinned)}
        onFocus={() => !isReturningFocus.current && hover(true)}
        onBlur={() => hover(false)}
        onMouseEnter={() => hover(true)}
        onMouseLeave={() => hover(false)}
        onKeyDown={onKeyDown}
        className={joinClassNames(
          'm-0 cursor-help rounded-sm border-0 bg-transparent p-0 font-[inherit] text-[inherit] text-ink underline decoration-2 underline-offset-[3px]',
          isSourced ? 'decoration-teal decoration-solid hover:bg-brand-soft' : 'decoration-amber decoration-dotted hover:bg-amber-soft',
        )}
      >
        {segment.text}
      </button>
      {isOpen &&
        position &&
        createPortal(
          <div
            ref={cardRef}
            id={cardId}
            role="dialog"
            aria-label={isSourced ? t.whereItComesFrom : t.noSource}
            onKeyDown={onKeyDown}
            onMouseEnter={() => hover(true)}
            onMouseLeave={() => hover(false)}
            style={{ position: 'fixed', top: position.top, left: position.left, width: CARD_WIDTH }}
            className="z-50 box-border flex flex-col gap-3 rounded-xl border border-line bg-surface p-3.5 shadow-lg"
          >
            <span className={joinClassNames('text-[11px] font-semibold tracking-wide uppercase', isSourced ? 'text-brand-strong' : 'text-amber-strong')}>
              {isSourced ? t.whereItComesFrom : t.noSource}
            </span>
            {segment.kind === 'sourced' ? (
              sourceFacts.map((fact) => <FactSourceView key={fact.id} fact={fact} agentId={agentId} />)
            ) : (
              <p className="m-0 text-[13px] leading-snug text-body">{segment.reason === 'mismatch' ? t.mismatchHint : t.unsourcedHint}</p>
            )}
          </div>,
          document.body,
        )}
    </>
  )
}

/**
 * The text of an answer with the figures that have a source underlined in teal, and the ones that
 * have none underlined in amber. Hover, focus or click a figure to read where it comes from. A
 * text without provenance is shown as it was. With `agentId`, a source card links to the step it
 * was read in on the agent's canvas.
 */
export function AnswerWithFigures({ text, provenance, agentId = null }: { text: string; provenance: RunProvenance | null; agentId?: string | null }) {
  const segments = splitAnswer(text, provenance)
  return (
    <>
      {segments.map((segment, index) => (
        <Fragment key={index}>{segment.kind === 'text' || !provenance ? segment.text : <Figure segment={segment} facts={provenance.facts} agentId={agentId} />}</Fragment>
      ))}
    </>
  )
}

/** One quiet line under the answer: what the underlines mean, and how many figures have no source. */
export function AnswerFiguresNote({ provenance }: { provenance: RunProvenance }) {
  const t = useT().agentRun.figureSource
  return (
    <p className="m-0 text-[12px] leading-snug text-muted">
      {t.legend}
      {provenance.unsourced.length > 0 && <span className="text-amber-strong"> {t.withoutSource(provenance.unsourced.length)}</span>}
    </p>
  )
}
