import { useState } from 'react'
import { addComment, deleteComment, listComments } from '@/api/teamActivity'
import { maxCommentLength, type CommentTarget } from '@/api/teamActivityTypes'
import { Button } from '@/components/ui'
import { hostCan } from '@/host'
import { useLoadedData } from '@/hooks/useRunData'
import { useStudioRole } from '@/hooks/useStudioRole'
import { toError } from '@/lib/errors'
import { formatRelativeTime } from '@/pages/home-dashboard/homeLinks'
import { useT } from '@/i18n'

function CommentList({ target }: { target: CommentTarget }) {
  const t = useT().agentRun
  const canWrite = useStudioRole() !== 'viewer'
  const { data, error, reload } = useLoadedData(() => listComments(target), [target.kind, target.id], `comments:${target.kind}:${target.id}`)
  if (error && !data) return <p className="m-0 text-[13px] text-muted">{t.commentsCouldNotLoad(error.message)}</p>
  if (!data) return <p className="m-0 text-[13px] text-muted">{t.commentsLoading}</p>
  if (!data.supported) return null
  return (
    <>
      {data.comments.length === 0 ? (
        <p className="m-0 text-[13px] leading-normal text-muted">{t.commentsNone}</p>
      ) : (
        <ul className="m-0 flex list-none flex-col gap-3 p-0">
          {data.comments.map((comment) => (
            <li key={comment.id} className="flex flex-col gap-0.5 rounded-xl border border-line bg-surface px-3.5 py-2.5">
              <span className="flex items-center justify-between gap-2 text-[12px] text-muted">
                <span>
                  <span className="font-medium text-ink">{comment.author.name}</span> · {formatRelativeTime(comment.createdAt)}
                </span>
                {comment.isMine && (
                  <button
                    type="button"
                    onClick={() => void deleteComment(comment.id).then(reload, reload)}
                    className="cursor-pointer border-0 bg-transparent p-0 text-[12px] text-muted underline"
                  >
                    {t.commentDelete}
                  </button>
                )}
              </span>
              <span className="whitespace-pre-wrap break-words text-body">{comment.text}</span>
            </li>
          ))}
        </ul>
      )}
      <CommentForm target={target} onSent={reload} canWrite={canWrite} />
    </>
  )
}

function CommentForm({ target, onSent, canWrite }: { target: CommentTarget; onSent: () => void; canWrite: boolean }) {
  const t = useT().agentRun
  const [text, setText] = useState('')
  const [problem, setProblem] = useState<string | null>(null)
  const [isSending, setIsSending] = useState(false)
  if (!canWrite) return <p className="m-0 text-[13px] leading-normal text-muted">{t.commentViewerNote}</p>

  async function send() {
    setIsSending(true)
    setProblem(null)
    try {
      await addComment(target, text)
      setText('')
      onSent()
    } catch (sendError) {
      setProblem(t.commentCouldNotSend(toError(sendError).message))
    } finally {
      setIsSending(false)
    }
  }

  return (
    <div className="flex flex-col gap-2">
      <textarea
        aria-label={t.commentPlaceholder}
        placeholder={t.commentPlaceholder}
        value={text}
        maxLength={maxCommentLength}
        rows={3}
        onChange={(event) => setText(event.target.value)}
        className="box-border w-full resize-y rounded-xl border border-line-strong bg-surface p-3 text-body"
      />
      {problem && <p className="m-0 text-[13px] text-danger">{problem}</p>}
      <Button size="sm" disabled={isSending || text.trim().length === 0} onClick={() => void send()} className="self-start">
        {t.commentSend}
      </Button>
    </div>
  )
}

/**
 * Team comments on a run, in the side panel of the review. Studio only; nothing shows in the
 * desktop app (no team) or while the server does not know the comment commands.
 */
export function RunComments({ runId }: { runId: string }) {
  const t = useT().agentRun
  if (!hostCan('teamCollaboration')) return null
  const target: CommentTarget = { kind: 'run', id: runId }
  return (
    <section aria-labelledby="run-comments-h" className="flex flex-col gap-2.5">
      <h2 id="run-comments-h" className="m-0 text-[15px] font-semibold">
        {t.commentsHeading}
      </h2>
      <CommentList target={target} />
    </section>
  )
}
