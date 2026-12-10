import { useState } from 'react'
import { answerBuildSpend } from '@/api/builder'
import type { BuildSpendNotice as BuildSpend } from '@/api/types'
import { Button } from '@/components/ui'
import { messages } from '@/i18n'
import { formatRupiah } from '@/lib/rupiah'

/**
 * What the build has spent on models so far against its limit, on one quiet line under the checklist, and the
 * question when the build waits for a yes to spend more (checking the result against the request and fixing it).
 * Nothing is shown before the first call is counted.
 */
export function BuildSpendNotice({ spend }: { spend: BuildSpend | null }) {
  const [answeredQuestionId, setAnsweredQuestionId] = useState<string | null>(null)
  if (!spend || (spend.spentIdr <= 0 && !spend.question)) return null
  const text = messages().buildSpend
  const question = spend.question ?? null
  const isAnswering = question !== null && answeredQuestionId === question.id

  const answer = (approve: boolean) => {
    if (!question) return
    setAnsweredQuestionId(question.id)
    // A question nobody waits for any more (the time ran out) needs nothing else: the build has gone on without it.
    void answerBuildSpend(question.id, approve).catch(() => setAnsweredQuestionId(null))
  }

  return (
    <div className="flex max-w-[92%] flex-col gap-2.5">
      <p className="m-0 text-[12.5px] text-muted" aria-live="polite">
        {text.spentOfLimit(formatRupiah(spend.spentIdr), formatRupiah(spend.limitIdr))}
      </p>
      {question && (
        <div role="alert" className="flex flex-col items-start gap-2.5 rounded-[14px] border border-line-strong bg-surface p-[18px]">
          <span className="font-semibold">{text.askTitle}</span>
          <span className="leading-normal text-body">{text.askBody(formatRupiah(question.aboveIdr), formatRupiah(question.uptoIdr))}</span>
          {isAnswering ? (
            <span className="text-[13px] text-muted">{text.answering}</span>
          ) : (
            <div className="flex gap-2">
              <Button size="sm" variant="primary" onClick={() => answer(true)}>
                {text.goOn}
              </Button>
              <Button size="sm" variant="secondary" onClick={() => answer(false)}>
                {text.stopHere}
              </Button>
            </div>
          )}
        </div>
      )}
    </div>
  )
}
