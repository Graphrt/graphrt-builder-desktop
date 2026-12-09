import { uploadPercent, useUploadProgress } from '@/api/uploadProgress'
import { useT } from '@/i18n'

/**
 * The upload in progress (Studio sends large files in pieces): the file, how far, and what to do
 * if the connection drops. Renders nothing when nothing is going up.
 */
export function UploadProgressNotice() {
  const t = useT().knowledge
  const progress = useUploadProgress()
  if (!progress) return null
  const percent = uploadPercent(progress)
  return (
    <div role="status" className="flex flex-col gap-2 rounded-[10px] border border-line bg-subtle px-3.5 py-3 text-[13px]">
      <span className="font-medium text-ink">{t.uploadingFile(progress.fileName, progress.fileNumber, progress.fileCount, percent)}</span>
      <progress max={100} value={percent} aria-label={t.uploadingFile(progress.fileName, progress.fileNumber, progress.fileCount, percent)} className="h-1.5 w-full accent-brand" />
      <span className="text-ink-2">{t.uploadKeepOpen}</span>
    </div>
  )
}
