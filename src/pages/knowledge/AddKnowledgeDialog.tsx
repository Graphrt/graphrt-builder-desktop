import { useEffect, useId, useRef } from 'react'
import { isWebLink } from '@/api/knowledge'
import type { KnowledgeSourceKind } from '@/api/knowledgeTypes'
import { FileDropZone } from '@/components/fileDrop'
import { Button, Icon, joinClassNames, popupBorderClassNames } from '@/components/ui'
import { keepTabFocusInside, useFocusOnOpenAndRestore } from '@/pages/onboarding/useDialogFocusTrap'
import { useT } from '@/i18n'
import { AddLinkForm } from './AddLinkForm'
import { knowledgeDropAccept, knowledgeDropHint } from './knowledgeDrop'

interface AddKnowledgeDialogProps {
  /** Something is being added; the dialog shows that and ignores Esc and the backdrop. */
  isAdding: boolean
  /** Why the last try failed, shown inside the dialog (null when nothing failed). */
  error: string | null
  onClose: () => void
  /** Adds the sources as a new knowledge base; true when it worked (the page then closes the dialog). */
  onAddSources: (sources: { kind: KnowledgeSourceKind; location: string }[]) => Promise<boolean>
  onChooseFiles: () => void
  onChooseFolder: () => void
}

/**
 * "Add knowledge": drop files or a folder, choose files, choose a folder or paste a website
 * link. Everything added starts a new knowledge base; the page closes the dialog once it is in
 * the list. Esc, a click on the backdrop and the close button close it; Tab stays inside.
 */
export function AddKnowledgeDialog({ isAdding, error, onClose, onAddSources, onChooseFiles, onChooseFolder }: AddKnowledgeDialogProps) {
  const t = useT().knowledge
  const titleId = useId()
  const hintId = useId()
  const dialogRef = useRef<HTMLDivElement>(null)
  const closeButtonRef = useRef<HTMLButtonElement>(null)
  useFocusOnOpenAndRestore(closeButtonRef)

  useEffect(() => {
    function handleKeyDown(event: KeyboardEvent) {
      if (event.key === 'Escape') {
        event.preventDefault()
        if (!isAdding) onClose()
        return
      }
      if (dialogRef.current) keepTabFocusInside(event, dialogRef.current)
    }
    document.addEventListener('keydown', handleKeyDown)
    return () => document.removeEventListener('keydown', handleKeyDown)
  }, [onClose, isAdding])

  return (
    <div
      data-testid="add-knowledge-backdrop"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget && !isAdding) onClose()
      }}
      className="fixed inset-0 z-50 box-border flex items-center justify-center overflow-y-auto bg-[rgba(24,24,27,0.45)] p-6"
    >
      <div
        ref={dialogRef}
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        aria-describedby={hintId}
        className={joinClassNames('box-border flex max-h-full w-full max-w-[640px] flex-col gap-4 overflow-y-auto rounded-[20px] bg-surface p-6 text-[14px] text-ink shadow-[0_24px_64px_rgba(0,0,0,0.18)]', popupBorderClassNames)}
      >
        <div className="flex items-start gap-3">
          <div className="flex min-w-0 flex-1 flex-col gap-1">
            <h2 id={titleId} className="m-0 text-[19px] font-semibold tracking-[-0.2px]">
              {t.addKnowledge}
            </h2>
            <span id={hintId} className="text-[13px] text-body">
              {t.addKnowledgeHint}
            </span>
          </div>
          <button
            ref={closeButtonRef}
            type="button"
            onClick={onClose}
            disabled={isAdding}
            aria-label={t.closeAddKnowledge}
            className="flex size-8 shrink-0 cursor-pointer items-center justify-center rounded-lg border-0 bg-transparent text-muted hover:bg-chip hover:text-ink disabled:cursor-default disabled:opacity-50"
          >
            <Icon name="close" size={16} />
          </button>
        </div>

        <FileDropZone
          itemDescription={t.filesOrFolder}
          accept={knowledgeDropAccept}
          multiple
          disabled={isAdding}
          onDrop={(droppedItems) => void onAddSources(droppedItems.map((item) => ({ kind: item.kind, location: item.path })))}
          chooseLabel={t.chooseFiles}
          onChoose={onChooseFiles}
          secondaryActions={
            <Button variant="secondary" size="sm" onClick={onChooseFolder} disabled={isAdding}>
              {t.chooseFolder}
            </Button>
          }
          hint={knowledgeDropHint()}
          onPaste={(event) => {
            const pastedText = event.clipboardData.getData('text')
            if (isWebLink(pastedText)) void onAddSources([{ kind: 'url', location: pastedText.trim() }])
          }}
        />
        <div className="flex flex-col gap-2">
          <span className="text-[13px] font-medium text-ink-2">{t.orAddWebsite}</span>
          <AddLinkForm label={t.websiteLinkNew} buttonText={t.addWebsite} onAddLink={async (url) => void (await onAddSources([{ kind: 'url', location: url }]))} />
        </div>
        {isAdding && (
          <p role="status" className="m-0 text-[13px] text-muted">
            {t.addingKnowledge}
          </p>
        )}
        {error && (
          <p role="alert" className="m-0 rounded-[10px] border border-danger-line bg-danger-tint px-3.5 py-3 text-[13px] text-danger">
            {error}
          </p>
        )}
      </div>
    </div>
  )
}
