import { Icon, type IconName } from '@/components/ui'

export interface FileChipProps {
  name: string
  /** Shown after the name; left out when not known (a file of an earlier visit). */
  sizeText?: string
  icon: IconName
  /** A small copy of a picture, shown instead of the icon. */
  thumbnail?: string | null
  /** The label of the remove button; without it the chip has no button (a file already sent). */
  removeLabel?: string
  onRemove?: () => void
}

/**
 * One file of a message as a small chip: a thumbnail or an icon, the name on one line, the size
 * and, while the message is not sent, a remove button. Used above a chat composer and under a
 * sent message.
 */
export function FileChip({ name, sizeText, icon, thumbnail, removeLabel, onRemove }: FileChipProps) {
  return (
    <li className="flex h-8 max-w-full min-w-0 items-center gap-1.5 rounded-lg border border-line-strong bg-surface pr-1 pl-2 text-[12px] text-ink">
      {thumbnail ? <img src={thumbnail} alt="" className="size-5 flex-none rounded object-cover" /> : <Icon name={icon} size={14} className="flex-none text-muted" />}
      <span title={name} className="max-w-[11rem] truncate font-medium">
        {name}
      </span>
      {sizeText && <span className="flex-none whitespace-nowrap text-muted">{sizeText}</span>}
      {onRemove ? (
        <button
          type="button"
          onClick={onRemove}
          aria-label={removeLabel}
          className="flex size-6 flex-none cursor-pointer items-center justify-center rounded-md border-0 bg-transparent text-muted hover:bg-chip hover:text-ink"
        >
          <Icon name="close" size={12} />
        </button>
      ) : (
        <span className="w-1 flex-none" />
      )}
    </li>
  )
}
