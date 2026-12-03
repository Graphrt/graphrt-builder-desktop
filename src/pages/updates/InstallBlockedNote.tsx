import { messages } from '@/i18n'

/**
 * "Move graphrt to the Applications folder first, open it from there, then update." when this
 * copy cannot replace itself (macOS: started from the disk image or a read-only folder).
 */
export function InstallBlockedNote() {
  return (
    <p role="alert" className="m-0 text-[13px] text-danger">
      {messages().lib.moveToApplicationsBeforeUpdating}
    </p>
  )
}
