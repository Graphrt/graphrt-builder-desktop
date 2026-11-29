import { useRef, useState, type FormEvent, type ReactNode } from 'react'
import { Link } from 'react-router-dom'
import { previewKnowledgeRetrieval } from '@/api/knowledge'
import type { KnowledgeBase, RetrievalPreview, RetrievalPreviewPassage } from '@/api/knowledgeTypes'
import { Badge, joinClassNames, Spinner } from '@/components/ui'
import { useKnowledgeBases } from '@/hooks/useKnowledge'
import { toError } from '@/lib/errors'
import { knowledgeDetailPath } from '@/routes'
import { compactButtonClassNames, fieldControlClassNames } from './FormControls'
import { SearchFieldIcon } from './PassageMatch'
import { previewText, splitMatches } from './retrievalTestText'
import { formatNumber, useT } from '@/i18n'

/** Passages longer than this are shortened (around the first match) until "Show full text". */
const PREVIEW_CHARS = 360
/** Highest number of passages one test may show (the backend's `MAX_PREVIEW_PASSAGES`). */
const MAX_TOP_K = 50

type Messages = ReturnType<typeof useT>['knowledgeRetrievalTest']

function formatScore(score: number): string {
  return formatNumber(score, { minimumFractionDigits: 2, maximumFractionDigits: 2 })
}

/**
 * Link to a passage in the "Indexing results" tab: its document chosen and the page holding it shown.
 *
 * @example
 * indexingLink('kb_1', passage) // "/knowledge/kb_1?view=indexing&doc=src_1%0Adoc&chunk=kb_1%3Adoc%3A3"
 */
export function indexingLink(knowledgeBaseId: string, passage: RetrievalPreviewPassage): string | null {
  if (!passage.sourceId) return null
  const params = new URLSearchParams({ view: 'indexing', doc: `${passage.sourceId}\n${passage.documentId}`, chunk: passage.id })
  return `${knowledgeDetailPath(knowledgeBaseId)}?${params.toString()}`
}

function HighlightedText({ text, terms }: { text: string; terms: string[] }) {
  return (
    <>
      {splitMatches(text, terms).map((part, index) =>
        part.isMatch ? (
          <mark key={index} className="rounded-[3px] bg-amber-soft text-ink [box-decoration-break:clone]">
            {part.text}
          </mark>
        ) : (
          <span key={index}>{part.text}</span>
        ),
      )}
    </>
  )
}

function locationFacts(passage: RetrievalPreviewPassage, t: Messages): string[] {
  if (passage.pages.length > 0) return [t.page(passage.pages.join(', '))]
  if (passage.charStart !== null && passage.charEnd !== null) return [t.characterRange(formatNumber(passage.charStart), formatNumber(passage.charEnd))]
  return []
}

function PassageStatus({ passage, t }: { passage: RetrievalPreviewPassage; t: Messages }) {
  if (passage.belowThreshold) return <Badge tone="amber">{t.belowThreshold}</Badge>
  if (passage.beyondAgentLimit) return <Badge>{t.beyondLimit}</Badge>
  return <Badge tone="ok">{t.givenToAgent}</Badge>
}

/** One retrieved passage: rank and score, where it is, the text with matched words marked. */
function RetrievedPassageCard({ passage, knowledgeBaseId }: { passage: RetrievalPreviewPassage; knowledgeBaseId: string }) {
  const t = useT().knowledgeRetrievalTest
  const [isExpanded, setIsExpanded] = useState(false)
  const isLong = passage.text.length > PREVIEW_CHARS
  const shownText = isExpanded || !isLong ? passage.text : previewText(passage.text, passage.matchedTerms, PREVIEW_CHARS)
  const link = indexingLink(knowledgeBaseId, passage)
  const isGiven = !passage.belowThreshold && !passage.beyondAgentLimit
  return (
    <li
      aria-label={`${t.rank(formatNumber(passage.rank))} ${passage.documentName}`}
      className={joinClassNames('flex min-w-0 gap-4 rounded-2xl border bg-surface p-4', isGiven ? 'border-line' : 'border-dashed border-line-strong opacity-90')}
    >
      <div className="flex w-14 shrink-0 flex-col items-center gap-1 pt-0.5">
        <span className="rounded-full bg-ink px-2 py-0.5 text-[12px] font-semibold text-inverse">{t.rank(formatNumber(passage.rank))}</span>
        <span className={joinClassNames('text-[13px] font-semibold tabular-nums', passage.belowThreshold ? 'text-amber-strong' : 'text-ink')} title={t.scoreLabel(formatScore(passage.score))}>
          {formatScore(passage.score)}
        </span>
      </div>
      <div className="flex min-w-0 flex-1 flex-col gap-2">
        <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1">
          <span className="min-w-0 max-w-full truncate text-[14px] font-semibold text-ink" title={passage.documentName}>
            {passage.documentName}
          </span>
          {locationFacts(passage, t).map((fact) => (
            <span key={fact} className="rounded-full bg-chip px-2 py-0.5 text-[11px] whitespace-nowrap text-ink-2">
              {fact}
            </span>
          ))}
          {passage.documentNeedsReindex && <Badge tone="amber">{t.oldSettings}</Badge>}
          <span className="ml-auto">
            <PassageStatus passage={passage} t={t} />
          </span>
        </div>
        {passage.heading && (
          <span className="truncate text-[12px] font-medium text-ink-2" title={passage.heading}>
            {passage.heading}
          </span>
        )}
        <p className="m-0 text-[13px] leading-relaxed break-words whitespace-pre-line text-body">
          <HighlightedText text={shownText} terms={passage.matchedTerms} />
        </p>
        <div className="flex flex-wrap items-center gap-x-4 gap-y-1.5">
          {passage.matchedTerms.length > 0 ? (
            <span className="flex min-w-0 flex-wrap items-center gap-1.5 text-[12px] text-muted">
              <span>{t.matchedWords}:</span>
              {passage.matchedTerms.map((term) => (
                <span key={term} className="rounded-full bg-amber-soft px-2 py-0.5 text-[11px] font-medium text-amber-strong">
                  {term}
                </span>
              ))}
            </span>
          ) : (
            <span className="text-[12px] text-muted">{t.noMatchedWords}</span>
          )}
          <span className="ml-auto flex items-center gap-4">
            {isLong && (
              <button type="button" onClick={() => setIsExpanded((current) => !current)} className="cursor-pointer border-0 bg-transparent p-0 text-[12px] font-medium text-brand-strong hover:underline">
                {isExpanded ? t.showLess : t.showFullText}
              </button>
            )}
            {link && (
              <Link to={link} className="text-[12px] font-medium whitespace-nowrap !text-brand-strong no-underline hover:underline">
                {t.showInIndexing} →
              </Link>
            )}
          </span>
        </div>
      </div>
    </li>
  )
}

function ModeSummary({ preview, t }: { preview: RetrievalPreview; t: Messages }) {
  const label = preview.mode === 'hybrid' ? t.modeHybrid : preview.mode === 'vector' ? t.modeVector : t.modeKeyword
  const detail =
    preview.mode === 'hybrid' ? t.modeHybridDetail(preview.weights.vector, preview.weights.keyword) : preview.mode === 'vector' ? t.modeVectorDetail : t.modeKeywordDetail
  return (
    <span className="flex flex-wrap items-center gap-2" aria-label={t.modeLabel}>
      <Badge tone="brand">{label}</Badge>
      <span className="text-[12px] text-muted">{detail}</span>
    </span>
  )
}

function Notice({ tone, children }: { tone: 'amber' | 'neutral'; children: ReactNode }) {
  return (
    <div
      role="status"
      className={joinClassNames(
        'flex flex-wrap items-center gap-3 rounded-2xl border px-5 py-4 text-[13px] leading-snug',
        tone === 'amber' ? 'border-amber-line bg-amber-tint text-amber-deep' : 'border-line bg-subtle text-muted',
      )}
    >
      {children}
    </div>
  )
}

interface ResultsProps {
  preview: RetrievalPreview
  knowledgeBase: KnowledgeBase | undefined
  isCurrentBase: boolean
  onReindex: () => void
}

function Results({ preview, knowledgeBase, isCurrentBase, onReindex }: ResultsProps) {
  const t = useT().knowledgeRetrievalTest
  const given = preview.passages.filter((passage) => !passage.belowThreshold && !passage.beyondAgentLimit).length
  const isSyncing = knowledgeBase?.status === 'syncing'
  return (
    <section aria-label={t.resultsLabel} className="flex flex-col gap-3">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <ModeSummary preview={preview} t={t} />
        {preview.passages.length > 0 && <span className="text-[12px] text-muted">{t.resultSummary(formatNumber(preview.passages.length), formatNumber(given))}</span>}
      </div>
      {preview.fallback && <Notice tone="amber">{preview.fallback === 'no_key' ? t.fallbackNoKey : t.fallbackUnavailable}</Notice>}
      {preview.needsReindex && (
        <Notice tone="amber">
          <span className="flex min-w-0 flex-[1_1_320px] flex-col gap-0.5">
            <span className="text-[14px] font-semibold">{t.staleTitle}</span>
            <span>{t.staleHint}</span>
          </span>
          {isCurrentBase ? (
            <button type="button" disabled={isSyncing} onClick={onReindex} className={compactButtonClassNames('primary')}>
              {t.reindex}
            </button>
          ) : (
            <Link to={`${knowledgeDetailPath(preview.knowledgeBaseId)}?view=indexing`} className={compactButtonClassNames('secondary')}>
              {t.openIndexing}
            </Link>
          )}
        </Notice>
      )}
      {preview.topK !== preview.agentTopK && preview.passages.length > 0 && <p className="m-0 text-[12px] text-muted">{t.topKDiffers(formatNumber(preview.agentTopK))}</p>}
      {preview.passageCount === 0 ? (
        <Notice tone="neutral">{t.emptyIndex}</Notice>
      ) : preview.passages.length === 0 ? (
        <Notice tone="neutral">{t.noMatch}</Notice>
      ) : (
        given === 0 &&
        preview.passages.every((passage) => passage.belowThreshold) && <Notice tone="amber">{t.allBelowThreshold(formatScore(preview.minScore))}</Notice>
      )}
      {preview.passages.length > 0 && (
        <ol className="m-0 flex list-none flex-col gap-3 p-0">
          {preview.passages.map((passage) => (
            <RetrievedPassageCard key={passage.id} passage={passage} knowledgeBaseId={preview.knowledgeBaseId} />
          ))}
        </ol>
      )}
    </section>
  )
}

interface RetrievalTestTabProps {
  /** The knowledge base of the screen, searched by default. */
  knowledgeBase: KnowledgeBase
  /** "Index again" for the knowledge base of the screen. */
  onReindex: () => void
}

/**
 * The "Test retrieval" tab of screen 18: a question, a knowledge base (this one by default) and
 * how many passages, then the passages an agent would get, ranked, searched by the backend
 * exactly as agent runs search (`preview_knowledge_retrieval`). Searches only on "Search", so
 * typing never spends embedding calls.
 */
export function RetrievalTestTab({ knowledgeBase, onReindex }: RetrievalTestTabProps) {
  const t = useT().knowledgeRetrievalTest
  const { data: knowledgeBases } = useKnowledgeBases()
  const [question, setQuestion] = useState('')
  const [chosenId, setChosenId] = useState(knowledgeBase.id)
  const [topKText, setTopKText] = useState('')
  const [preview, setPreview] = useState<RetrievalPreview | null>(null)
  const [error, setError] = useState<Error | null>(null)
  const [isSearching, setIsSearching] = useState(false)
  const latestRequest = useRef(0)
  const choices = knowledgeBases && knowledgeBases.length > 0 ? knowledgeBases : [knowledgeBase]
  const chosen = choices.find((candidate) => candidate.id === chosenId) ?? (chosenId === knowledgeBase.id ? knowledgeBase : undefined)
  const agentTopK = chosen?.settings.passagesPerAnswer ?? knowledgeBase.settings.passagesPerAnswer
  const minScore = chosen?.settings.minScore ?? 0
  const parsedTopK = Number.parseInt(topKText, 10)
  const topK = Number.isFinite(parsedTopK) ? Math.min(Math.max(parsedTopK, 1), MAX_TOP_K) : null

  const search = (event: FormEvent) => {
    event.preventDefault()
    const trimmed = question.trim()
    if (!trimmed) return
    const request = latestRequest.current + 1
    latestRequest.current = request
    setIsSearching(true)
    setError(null)
    previewKnowledgeRetrieval(chosenId, trimmed, topK)
      .then((result) => {
        if (latestRequest.current === request) setPreview(result)
      })
      .catch((searchError: unknown) => {
        if (latestRequest.current === request) {
          setPreview(null)
          setError(toError(searchError))
        }
      })
      .finally(() => {
        if (latestRequest.current === request) setIsSearching(false)
      })
  }

  return (
    <div className="flex flex-col gap-5">
      <form onSubmit={search} className="flex flex-col gap-4 rounded-2xl border border-line bg-surface p-5">
        <div className="flex flex-col gap-1">
          <h2 className="m-0 text-[16px] font-semibold">{t.title}</h2>
          <p className="m-0 max-w-[760px] text-[13px] leading-snug text-muted">{t.intro}</p>
        </div>
        <div className="grid grid-cols-1 items-end gap-3 md:grid-cols-[minmax(0,1fr)_minmax(180px,240px)] xl:grid-cols-[minmax(0,1fr)_240px_120px_auto]">
          <label className="flex min-w-0 flex-col gap-1.5">
            <span className="text-[12px] font-medium text-ink-2">{t.questionLabel}</span>
            <span className="box-border flex h-10 items-center gap-2.5 rounded-[10px] border border-line-strong bg-surface px-3 focus-within:border-brand">
              <SearchFieldIcon />
              <input
                type="search"
                value={question}
                placeholder={t.questionPlaceholder}
                onChange={(event) => setQuestion(event.target.value)}
                className="min-w-0 flex-1 border-0 bg-transparent text-[14px] text-ink outline-none"
              />
            </span>
          </label>
          <label className="flex min-w-0 flex-col gap-1.5">
            <span className="text-[12px] font-medium text-ink-2">{t.knowledgeBaseLabel}</span>
            <select value={chosenId} onChange={(event) => setChosenId(event.target.value)} className={joinClassNames(fieldControlClassNames, 'w-full min-w-0 truncate')}>
              {choices.map((candidate) => (
                <option key={candidate.id} value={candidate.id}>
                  {candidate.name}
                </option>
              ))}
            </select>
          </label>
          <label className="flex min-w-0 flex-col gap-1.5">
            <span className="text-[12px] font-medium text-ink-2">{t.topKLabel}</span>
            <input
              type="number"
              inputMode="numeric"
              min={1}
              max={MAX_TOP_K}
              value={topKText}
              placeholder={String(agentTopK)}
              onChange={(event) => setTopKText(event.target.value)}
              className={joinClassNames(fieldControlClassNames, 'w-full')}
            />
          </label>
          <button type="submit" disabled={question.trim() === '' || isSearching} className={compactButtonClassNames('primary', 'h-10 gap-2 px-5')}>
            {isSearching && <Spinner className="size-3.5" />}
            {isSearching ? t.searching : t.search}
          </button>
        </div>
        <p className="m-0 text-[12px] text-muted">
          {minScore > 0 ? t.agentSettings(formatNumber(agentTopK), formatScore(minScore)) : t.agentSettingsNoThreshold(formatNumber(agentTopK))}
        </p>
      </form>

      <div aria-live="polite" className={joinClassNames('flex flex-col gap-3', isSearching && 'opacity-60')}>
        {error && (
          <p role="alert" className="m-0 rounded-[10px] border border-danger-line bg-danger-tint px-3.5 py-3 text-[13px] text-danger">
            {t.couldNotSearch(error.message)}
          </p>
        )}
        {preview && !error && (
          <Results preview={preview} knowledgeBase={choices.find((candidate) => candidate.id === preview.knowledgeBaseId)} isCurrentBase={preview.knowledgeBaseId === knowledgeBase.id} onReindex={onReindex} />
        )}
      </div>
    </div>
  )
}
