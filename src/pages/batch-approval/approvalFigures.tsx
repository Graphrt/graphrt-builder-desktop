import { useEffect, useMemo, useState } from 'react'
import { getRunProvenance } from '@/api/runProvenance'
import type { RunProvenance } from '@/api/runProvenanceTypes'
import type { PendingApproval } from '@/api/runReviewTypes'
import { AnswerFiguresNote, AnswerWithFigures } from '@/pages/agent-run/AnswerFigures'
import { splitAnswer } from '@/pages/agent-run/figureSegments'
import { initialApprovalValues } from '@/pages/agent-run/approvalForm'
import { readablePrompt } from '@/pages/agent-run/readablePrompt'
import { useT } from '@/i18n'

/** What the agent wrote in a question, as the person first reads it: its prompt and the text its fields start with. */
export function approvalTexts(approval: PendingApproval): string[] {
  const values = initialApprovalValues(approval)
  const fieldTexts = approval.fields.map((field) => values[field.name]).filter((value): value is string => typeof value === 'string')
  const texts = [approval.prompt ? readablePrompt(approval.prompt) : '', ...fieldTexts]
  return texts.map((text) => text.trim()).filter((text) => text.length > 0)
}

/**
 * Where the figures of one question's texts come from, read from the run's own events (the same
 * trace as the run result). Each question asks for its own text, so a figure that only looks like
 * one in another question's text is not underlined there. Null while loading, for a run without
 * facts, and when the trace cannot be read: the sources only add underlines, so the questions
 * stay usable without them.
 */
export function useApprovalProvenance(runId: string, approval: PendingApproval): RunProvenance | null {
  const [provenance, setProvenance] = useState<RunProvenance | null>(null)
  const text = useMemo(() => approvalTexts(approval).join('\n\n'), [approval])
  useEffect(() => {
    if (!text) {
      setProvenance(null)
      return
    }
    let isCurrent = true
    getRunProvenance(runId, text).then(
      (found) => isCurrent && setProvenance(found),
      (provenanceError: unknown) => {
        console.warn(`Could not read the sources of the figures of run ${runId}`, provenanceError)
        if (isCurrent) setProvenance(null)
      },
    )
    return () => {
      isCurrent = false
    }
  }, [runId, text])
  return provenance
}

/**
 * The text of a question with its figures underlined (teal with a source, amber without), the
 * same marks and cards as the run result, and the one line that says what they mean. Nothing for a
 * question whose texts hold no figure the run has something to say about.
 */
export function ApprovalFigures({ approval, provenance, agentId }: { approval: PendingApproval; provenance: RunProvenance | null; agentId: string }) {
  const t = useT().agentRun
  const texts = approvalTexts(approval).filter((text) => splitAnswer(text, provenance).some((segment) => segment.kind !== 'text'))
  if (!provenance || texts.length === 0) return null
  return (
    <section aria-label={t.figuresInThisQuestion} className="flex flex-col gap-1.5 rounded-[10px] border border-line bg-brand-soft px-3 py-2.5">
      {texts.map((text) => (
        <p key={text} className="m-0 text-[13px] leading-normal break-words whitespace-pre-wrap text-ink">
          <AnswerWithFigures text={text} provenance={provenance} agentId={agentId} />
        </p>
      ))}
      <AnswerFiguresNote provenance={provenance} />
    </section>
  )
}
