import { useRef, useState } from 'react'
import { pathsOfPageFiles, pickFilePaths, picksFilesInPage } from '@/api/fileDrop'
import { FileDropZone, type FileDropAccept } from '@/components/fileDrop'
import { Icon } from '@/components/ui'
import { lastPathSegment } from '@/lib/fileDrop'
import { toError } from '@/lib/errors'
import { messages, useT } from '@/i18n'

/** File types the builder reads the structure of (keep in sync with `agent_builder::file_structure`). */
export const exampleFileExtensions = ['xlsx', 'xlsm', 'xls', 'csv', 'tsv', 'parquet', 'pptx'] as const

/** Most example files one build takes (`MAX_EXAMPLE_FILES` in the backend). */
export const maxExampleFiles = 6

const exampleFileDropAccept: FileDropAccept = { files: true, folders: false, extensions: exampleFileExtensions }

interface ExampleFilesPickerProps {
  /** Chosen paths (absolute in the desktop app, names in the browser preview). */
  paths: string[]
  onChange: (paths: string[]) => void
}

/**
 * "Add example files" under the job description (task agents): a small link that opens a
 * compact drop zone with a Choose button, and the chosen files as removable chips. The builder
 * reads only their sheet names, column names and deck marks, so it does not guess them.
 */
export function ExampleFilesPicker({ paths, onChange }: ExampleFilesPickerProps) {
  const t = useT().newAgent.exampleFiles
  const [isOpen, setIsOpen] = useState(paths.length > 0)
  const [pickError, setPickError] = useState<string | null>(null)
  const browserInputRef = useRef<HTMLInputElement>(null)

  const addPaths = (newPaths: string[]) => {
    if (newPaths.length === 0) return
    setPickError(null)
    const merged = [...paths, ...newPaths.filter((path) => !paths.includes(path))]
    if (merged.length > maxExampleFiles) setPickError(messages().newAgent.exampleFiles.tooMany(maxExampleFiles))
    onChange(merged.slice(0, maxExampleFiles))
  }

  const choose = () => {
    if (picksFilesInPage()) {
      browserInputRef.current?.click()
      return
    }
    pickFilePaths(messages().newAgent.exampleFiles.chooseTitle, true)
      .then(addPaths)
      .catch((error: unknown) => setPickError(messages().newAgent.exampleFiles.couldNotOpenPicker(toError(error).message)))
  }

  if (!isOpen) {
    return (
      <button
        type="button"
        onClick={() => setIsOpen(true)}
        className="flex cursor-pointer items-center gap-1.5 self-start border-0 bg-transparent p-0 text-[13px] font-medium text-ink-2 hover:text-ink"
      >
        <Icon name="paperclip" size={14} />
        {t.add}
      </button>
    )
  }

  return (
    <div className="flex flex-col gap-2">
      <FileDropZone
        compact
        multiple
        itemDescription={t.itemDescription}
        accept={exampleFileDropAccept}
        onDrop={(droppedItems) => addPaths(droppedItems.map((item) => item.path))}
        chooseLabel={t.choose}
        onChoose={choose}
        hint={t.help}
      />
      <input
        ref={browserInputRef}
        type="file"
        hidden
        multiple
        accept={exampleFileExtensions.map((extension) => `.${extension}`).join(',')}
        aria-label={t.chooseTitle}
        onChange={(event) => {
          const pickedFiles = Array.from(event.target.files ?? [])
          event.target.value = ''
          pathsOfPageFiles(pickedFiles)
            .then(addPaths)
            .catch((error: unknown) => setPickError(messages().platform.couldNotUploadFiles(toError(error).message)))
        }}
      />
      {pickError && (
        <p role="alert" className="m-0 text-[12px] text-danger">
          {pickError}
        </p>
      )}
      {paths.length > 0 && (
        <ul aria-label={t.chosen} className="m-0 flex list-none flex-wrap gap-1.5 p-0">
          {paths.map((path) => (
            <li key={path} className="flex items-center gap-1.5 rounded-full border border-line bg-surface py-1 pr-1 pl-2.5 text-[13px]">
              <Icon name="file" size={13} />
              <span className="max-w-[220px] truncate" title={path}>
                {lastPathSegment(path)}
              </span>
              <button
                type="button"
                onClick={() => onChange(paths.filter((chosenPath) => chosenPath !== path))}
                aria-label={t.remove(lastPathSegment(path))}
                className="inline-flex size-6 cursor-pointer items-center justify-center rounded-full border-0 bg-transparent text-muted hover:bg-chip hover:text-ink"
              >
                <Icon name="close" size={12} />
              </button>
            </li>
          ))}
        </ul>
      )}
    </div>
  )
}
