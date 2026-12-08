import { useState } from 'react'
import { Link } from 'react-router-dom'
import type { KnowledgeBase, KnowledgeBaseDetail, KnowledgeSource } from '@/api/knowledgeTypes'
import { joinClassNames, Select } from '@/components/ui'
import { knowledgeDetailPath, routePaths } from '@/routes'
import { SectionHeading, compactButtonClassNames, fieldControlClassNames } from '../knowledge/FormControls'
import { SourceTypeTile, detectSourceType } from '../knowledge/SourceTypeTile'
import { listRowClassNames } from './ChatbotSetupSections'
import { messages } from '@/i18n'

/**
 * Knowledge of the chatbot setup (screen 14): the knowledge bases the bot answers from,
 * each with its sources, plus adding (attaching) one of your knowledge bases and removing
 * (detaching) one. Sources themselves are managed on the knowledge detail screen (18).
 */

function describeSource(source: KnowledgeSource): { text: string; isProgress: boolean } {
  switch (source.status) {
    case 'indexed':
      return { text: messages().chatbot.passagecountPassagesReady(source.passageCount), isProgress: false }
    case 'failed':
      return { text: source.statusMessage ?? messages().chatbot.couldNotBeRead, isProgress: false }
    default:
      return { text: messages().chatbot.reading, isProgress: true }
  }
}

function SourceRow({ source, isLast }: { source: KnowledgeSource; isLast: boolean }) {
  const description = describeSource(source)
  return (
    <li className={joinClassNames(listRowClassNames, !isLast && 'border-b border-chip')}>
      <SourceTypeTile type={source.kind === 'url' ? 'WEB' : detectSourceType(source.name)} />
      <span className="flex flex-auto flex-col">
        <span className="font-medium">{source.name}</span>
        <span className={joinClassNames('text-[12px]', description.isProgress ? 'text-brand-strong' : 'text-muted')}>{description.text}</span>
      </span>
    </li>
  )
}

function AttachedKnowledgeBase({ detail, isBusy, onDetach }: { detail: KnowledgeBaseDetail; isBusy: boolean; onDetach: () => void }) {
  const { knowledgeBase, sources } = detail
  return (
    <div className="flex flex-col gap-2">
      <div className="flex items-center justify-between gap-2">
        <Link to={knowledgeDetailPath(knowledgeBase.id)} className="text-[13px] font-medium">
          {knowledgeBase.name} {messages().chatbot.manage}
        </Link>
        <button
          type="button"
          aria-label={messages().chatbot.removeName(knowledgeBase.name)}
          disabled={isBusy}
          onClick={onDetach}
          className="size-8 cursor-pointer rounded-lg border-0 bg-transparent text-muted hover:bg-chip"
        >
          ×
        </button>
      </div>
      {sources.length === 0 ? (
        <p className="m-0 text-[13px] text-muted">{messages().chatbot.noFilesOrLinksInIt}</p>
      ) : (
        <ul className="m-0 list-none rounded-xl border border-line p-0">
          {sources.map((source, index) => (
            <SourceRow key={source.id} source={source} isLast={index === sources.length - 1} />
          ))}
        </ul>
      )}
    </div>
  )
}

function AttachForm({ available, isBusy, onAttach, onCancel }: { available: KnowledgeBase[]; isBusy: boolean; onAttach: (knowledgeBaseId: string) => void; onCancel: () => void }) {
  const [chosenId, setChosenId] = useState(available[0]?.id ?? '')
  if (available.length === 0) {
    return (
      <p className="m-0 text-[13px] text-muted">
        {messages().chatbot.noOtherKnowledgeBasesYet}{' '}<Link to={routePaths.knowledge}>{messages().chatbot.createOneInKnowledge}</Link>
      </p>
    )
  }
  // Not a <form>: this sits inside the setup form, and a nested form's button submitted the
  // outer one in the desktop's web view, so "Use it" did nothing.
  return (
    <div className="flex flex-wrap items-center gap-2">
      <label className="flex flex-auto flex-col gap-1.5">
        <span className="text-[12px] font-medium text-ink-2">{messages().chatbot.knowledgeBase}</span>
        <Select value={chosenId} onChange={setChosenId} options={available.map((knowledgeBase) => ({ value: knowledgeBase.id, label: knowledgeBase.name }))} className={joinClassNames(fieldControlClassNames, 'px-2.5')} />
      </label>
      <div className="flex gap-2 self-end">
        <button type="button" disabled={isBusy || !chosenId} onClick={() => onAttach(chosenId)} className={compactButtonClassNames('primary')}>
          {messages().chatbot.useIt}
        </button>
        <button type="button" onClick={onCancel} className={compactButtonClassNames('secondary')}>
          {messages().chatbot.cancel}
        </button>
      </div>
    </div>
  )
}

interface KnowledgeSectionProps {
  attached: KnowledgeBaseDetail[]
  /** Your knowledge bases not attached yet. */
  available: KnowledgeBase[]
  isBusy: boolean
  onAttach: (knowledgeBaseId: string) => void
  onDetach: (knowledgeBaseId: string) => void
}

export function KnowledgeSection({ attached, available, isBusy, onAttach, onDetach }: KnowledgeSectionProps) {
  const [isPicking, setIsPicking] = useState(false)
  return (
    <section aria-labelledby="k-h" className="flex flex-col gap-3">
      <SectionHeading id="k-h">{messages().chatbot.knowledge}</SectionHeading>
      {attached.length === 0 && <p className="m-0 text-[13px] text-muted">{messages().chatbot.theChatbotDoesNotAnswerFrom}</p>}
      {attached.map((detail) => (
        <AttachedKnowledgeBase key={detail.knowledgeBase.id} detail={detail} isBusy={isBusy} onDetach={() => onDetach(detail.knowledgeBase.id)} />
      ))}
      {isPicking ? (
        <AttachForm
          available={available}
          isBusy={isBusy}
          onCancel={() => setIsPicking(false)}
          onAttach={(knowledgeBaseId) => {
            setIsPicking(false)
            onAttach(knowledgeBaseId)
          }}
        />
      ) : (
        <button
          type="button"
          onClick={() => setIsPicking(true)}
          className="h-12 cursor-pointer rounded-xl border border-dashed border-line-heavy bg-subtle text-[14px] font-medium text-ink-2 hover:bg-canvas"
        >
          {messages().chatbot.addAKnowledgeBase}
        </button>
      )}
    </section>
  )
}
