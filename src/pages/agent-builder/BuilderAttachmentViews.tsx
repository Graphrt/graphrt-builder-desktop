import { FileChip, formatFileSize } from '@/components/files'
import { Icon } from '@/components/ui'
import { messages } from '@/i18n'
import { builderChatExtensions, type BuilderAttachments, type FileChipData } from './builderAttachments'

/** The paperclip next to Send: opens the picker. The hidden input behind it serves the browser preview and Studio. */
export function AttachButton({ attachments, disabled }: { attachments: BuilderAttachments; disabled: boolean }) {
  const t = messages().builder.attachments
  return (
    <>
      <button
        type="button"
        onClick={attachments.choose}
        disabled={disabled}
        aria-label={t.attach}
        title={`${t.attach}. ${t.hint}`}
        className="flex size-9 shrink-0 cursor-pointer items-center justify-center rounded-[9px] border-0 bg-transparent text-muted hover:bg-subtle hover:text-ink disabled:cursor-not-allowed disabled:opacity-50"
      >
        <Icon name="paperclip" size={18} />
      </button>
      <input
        ref={attachments.browserInput.ref}
        type="file"
        hidden
        multiple
        accept={builderChatExtensions.map((extension) => `.${extension}`).join(',')}
        aria-label={t.chooseTitle}
        onChange={attachments.browserInput.onChange}
      />
    </>
  )
}

/** The files waiting to be sent, above the message box: a chip each (a thumbnail for a picture), then why any file was refused. */
export function ComposerAttachments({ attachments }: { attachments: BuilderAttachments }) {
  const t = messages().builder.attachments
  const { items, notices, isChecking, remove } = attachments
  if (items.length === 0 && notices.length === 0 && !isChecking) return null
  return (
    <div className="flex min-w-0 flex-col gap-1.5">
      {items.length > 0 && (
        <ul aria-label={t.listLabel} className="m-0 flex min-w-0 list-none flex-wrap gap-1.5 p-0">
          {items.map((item) => (
            <FileChip
              key={item.id}
              name={item.name}
              sizeText={formatFileSize(item.sizeBytes)}
              icon={item.kind === 'picture' ? 'image' : 'file'}
              thumbnail={item.thumbnail}
              removeLabel={t.remove(item.name)}
              onRemove={() => remove(item.id)}
            />
          ))}
        </ul>
      )}
      {isChecking && (
        <span role="status" className="text-[12px] text-muted">
          {t.checking}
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

/** The files that went with a message, under its text (no remove button; a saved message has names only). */
export function SentFileChips({ files }: { files: readonly FileChipData[] }) {
  if (files.length === 0) return null
  return (
    <ul aria-label={messages().builder.attachments.sentLabel} className="m-0 mt-2 flex min-w-0 list-none flex-wrap gap-1.5 p-0">
      {files.map((file, index) => (
        <FileChip
          key={`${file.name}-${index}`}
          name={file.name}
          sizeText={file.sizeBytes === undefined ? undefined : formatFileSize(file.sizeBytes)}
          icon={file.kind === 'picture' ? 'image' : 'file'}
          thumbnail={file.thumbnail}
        />
      ))}
    </ul>
  )
}
