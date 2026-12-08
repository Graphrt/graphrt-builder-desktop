import { messages } from '@/i18n'
import { FileChip } from './FileChip'
import { fileKindIcon, formatFileSize } from './fileDisplay'
import type { ChatAttachments } from './useChatAttachments'

/** What the agent takes, in one line, shown while files are being added. */
function takesHint(attachments: ChatAttachments): string {
  const { readsFiles, seesPictures } = attachments.abilities
  if (readsFiles && seesPictures) return messages().files.takesFilesAndPictures
  return readsFiles ? messages().files.takesFilesOnly : messages().files.takesPicturesOnly
}

/**
 * The files waiting to be sent, above a chat composer: one chip per file (name on one line, size,
 * a remove button), then the notices for files that were refused. Renders nothing when there is
 * nothing to say.
 *
 * @param attachments - The composer's attachments (ChatAttachments, from `useChatAttachments`)
 *
 * @example
 * <AttachmentTray attachments={attachments} />
 */
export function AttachmentTray({ attachments }: { attachments: ChatAttachments }) {
  const { pending, notices, isAttaching, remove } = attachments
  if (pending.length === 0 && notices.length === 0 && !isAttaching) return null
  return (
    <div className="ui-block flex min-w-0 flex-col gap-1.5">
      {pending.length > 0 && (
        <ul aria-label={messages().files.attached} className="m-0 flex min-w-0 list-none flex-wrap gap-1.5 p-0">
          {pending.map((card) => (
            <FileChip
              key={card.reference}
              name={card.name}
              sizeText={formatFileSize(card.sizeBytes)}
              icon={fileKindIcon(card.kind)}
              removeLabel={messages().files.remove(card.name)}
              onRemove={() => remove(card)}
            />
          ))}
        </ul>
      )}
      {isAttaching && (
        <span role="status" className="truncate text-[12px] text-muted">
          {messages().files.attaching} {takesHint(attachments)}
        </span>
      )}
      {notices.map((notice) => (
        <p key={notice} role="alert" className="m-0 text-[12px] leading-[1.4] text-amber-strong">
          {notice}
        </p>
      ))}
    </div>
  )
}
