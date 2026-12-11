import { useState } from 'react'
import { useT } from '@/i18n'

interface InternalRecipientsRowProps {
  recipients: string[]
  /** Saves the list; false when it was refused (the page says why). */
  onSave: (recipients: string[]) => Promise<boolean>
}

/** The entries of a comma or line separated list, without empty ones. */
function readEntries(text: string): string[] {
  return text.split(/[,;\n]/).map((entry) => entry.trim()).filter((entry) => entry !== '')
}

/**
 * Settings › Runner › Your team: who agents may message without an approval. Saved when the field
 * loses focus or on Enter; a refused entry stays in the field so it can be corrected.
 */
export function InternalRecipientsRow({ recipients, onSave }: InternalRecipientsRowProps) {
  const t = useT().settings
  // Null while the field shows the saved list (which the backend normalizes).
  const [draftText, setDraftText] = useState<string | null>(null)
  const savedText = recipients.join(', ')

  const commit = async () => {
    if (draftText === null) return
    const entries = readEntries(draftText)
    if (entries.join(', ') === savedText || (await onSave(entries))) setDraftText(null)
  }

  return (
    <div className="flex flex-col gap-2 border-b border-chip py-3.5">
      <label htmlFor="internal-recipients" className="flex flex-col gap-0.5">
        <span className="font-medium">{t.internalRecipients}</span>
        <span className="text-[13px] text-body">{t.internalRecipientsHint}</span>
      </label>
      <input
        id="internal-recipients"
        type="text"
        value={draftText ?? savedText}
        placeholder="acme.com, #finance"
        onChange={(event) => setDraftText(event.target.value)}
        onBlur={() => void commit()}
        onKeyDown={(event) => {
          if (event.key === 'Enter') void commit()
        }}
        className="h-9 w-full rounded-[9px] border border-line-strong bg-surface px-2.5 font-sans text-[14px] text-ink"
      />
    </div>
  )
}
