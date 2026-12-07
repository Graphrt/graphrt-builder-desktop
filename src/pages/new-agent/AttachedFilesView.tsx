import { Icon } from '@/components/ui'
import type { FileRole } from '@/api/types'
import { lastPathSegment } from '@/lib/fileDrop'
import { useT } from '@/i18n'
import { attachableExtensions, type AttachedFile, type AttachedFiles } from './attachedFiles'

const roleOrder: FileRole[] = ['example', 'context', 'knowledge']

/**
 * "Attach files": the button that opens the picker (it is also what the keyboard uses; dropping a
 * file anywhere on the prompt box does the same) and, for the browser preview and Studio, the
 * hidden file input behind it.
 */
export function AttachFilesButton({ attached, hasHint = false }: { attached: AttachedFiles; hasHint?: boolean }) {
  const t = useT().newAgent.attachFiles
  return (
    <>
      <button
        type="button"
        onClick={attached.choose}
        className="flex min-h-8 cursor-pointer items-center gap-1.5 rounded-[9px] border border-line-strong bg-transparent px-2.5 text-[13px] font-medium text-ink-2 hover:border-ink hover:text-ink"
      >
        <Icon name="paperclip" size={14} />
        {t.button}
      </button>
      {hasHint && <span className="text-[12px] text-muted">{t.buttonHint}</span>}
      <input
        ref={attached.browserInput.ref}
        type="file"
        hidden
        multiple
        accept={attachableExtensions.map((extension) => `.${extension}`).join(',')}
        aria-label={t.chooseTitle}
        onChange={attached.browserInput.onChange}
      />
    </>
  )
}

function RoleSelect({ file, onChange }: { file: AttachedFile; onChange: (role: FileRole) => void }) {
  const t = useT().newAgent.attachFiles
  const name = lastPathSegment(file.path)
  return (
    <select
      aria-label={t.roleLabel(name)}
      value={file.role ?? ''}
      disabled={file.isChecking}
      onChange={(event) => onChange(event.target.value as FileRole)}
      className={`h-8 max-w-full cursor-pointer rounded-[8px] border bg-surface px-2 text-[13px] text-ink ${file.role === null && !file.isChecking ? 'border-danger-line' : 'border-line-strong'}`}
    >
      {file.role === null && <option value="">{file.isChecking ? t.checking : t.chooseRole}</option>}
      {roleOrder
        .filter((role) => file.allowed.includes(role))
        .map((role) => (
          <option key={role} value={role}>
            {t.roles[role]}
          </option>
        ))}
    </select>
  )
}

/**
 * The attached files, one row each: the file's name, what it is for (a menu, so the person can change
 * what the builder decided) and one line saying why, or the question when the builder could not tell.
 * Nothing runs before the person has seen these rows: the build button waits for every file to have a role.
 */
export function AttachedFilesList({ attached }: { attached: AttachedFiles }) {
  const t = useT().newAgent.attachFiles
  if (attached.files.length === 0 && !attached.notice) return null
  return (
    <div className="flex flex-col gap-2">
      {attached.files.length > 0 && (
        <ul aria-label={t.listLabel} className="m-0 flex list-none flex-col gap-2 p-0">
          {attached.files.map((file) => {
            const name = lastPathSegment(file.path)
            const isAsking = file.role === null && !file.isChecking
            const line = file.isChecking ? t.checking : isAsking ? t.ask(name) : file.role ? t.roleHints[file.role] : ''
            const why = !file.isChecking && file.reason ? t.reasons[file.reason] : null
            return (
              <li key={file.path} className="flex flex-col gap-1 rounded-[12px] border border-line bg-subtle px-3 py-2 text-[13px]">
                <div className="flex flex-wrap items-center gap-2">
                  <Icon name="file" size={13} />
                  <span className="min-w-0 max-w-[260px] flex-[0_1_auto] truncate font-medium" title={file.path}>
                    {name}
                  </span>
                  <RoleSelect file={file} onChange={(role) => attached.setRole(file.path, role)} />
                  <button
                    type="button"
                    onClick={() => attached.remove(file.path)}
                    aria-label={t.remove(name)}
                    className="ml-auto inline-flex size-6 cursor-pointer items-center justify-center rounded-full border-0 bg-transparent text-muted hover:bg-chip hover:text-ink"
                  >
                    <Icon name="close" size={12} />
                  </button>
                </div>
                <p className={`m-0 text-[12px] leading-normal ${isAsking ? 'font-medium text-danger' : 'text-muted'}`}>
                  {line}
                  {why && !file.isChecking ? ` ${why}.` : ''}
                </p>
              </li>
            )
          })}
        </ul>
      )}
      {attached.notice && (
        <p role="alert" className="m-0 text-[12px] text-danger">
          {attached.notice}
        </p>
      )}
    </div>
  )
}
