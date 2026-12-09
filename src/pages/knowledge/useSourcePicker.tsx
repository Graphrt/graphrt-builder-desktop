import { useRef, type ReactElement } from 'react'
import { pathOfUploadedFolder, pathsOfPageFiles, picksFilesInPage } from '@/api/fileDrop'
import { messages } from '@/i18n'
import { hostCan } from '@/host'
import { pickKnowledgeFiles, pickKnowledgeFolder, SUPPORTED_KNOWLEDGE_EXTENSIONS } from '@/api/knowledge'
import type { KnowledgeSourceKind } from '@/api/knowledgeTypes'

/** Files or one folder chosen by the user. */
export interface PickedSources {
  kind: Extract<KnowledgeSourceKind, 'file' | 'folder'>
  /** Absolute paths in the desktop app, paths on the server in Studio, plain names in the browser preview. */
  locations: string[]
}

interface SourcePicker {
  pickFiles: () => void
  pickFolder: () => void
  /** Hidden inputs the browser preview needs; render once. */
  pickerInputs: ReactElement
}

const acceptedFileTypes = SUPPORTED_KNOWLEDGE_EXTENSIONS.map((extension) => `.${extension}`).join(',')

function isSupportedDocument(file: File): boolean {
  return SUPPORTED_KNOWLEDGE_EXTENSIONS.some((extension) => file.name.toLowerCase().endsWith(`.${extension}`))
}

/**
 * What picking in the page makes of the files in Studio: one file is a file source; several files, or
 * a folder, go up into one folder on the server and make one folder source (a folder named like the
 * picked one, or "Uploaded files" with the date).
 */
async function uploadPicked(files: File[], folderName: string | null): Promise<PickedSources> {
  if (folderName === null && files.length === 1) return { kind: 'file', locations: await pathsOfPageFiles(files, { resumable: true }) }
  const name = folderName ?? `${messages().knowledge.uploadedFilesName} ${new Date().toISOString().slice(0, 10)}`
  const entries = files.map((file) => ({ file, path: `${name}/${folderName === null ? file.name : relativeInside(file, name)}` }))
  return { kind: 'folder', locations: [await pathOfUploadedFolder(entries)] }
}

/** The path of a picked folder's file below the folder (`hr/leave.pdf`). */
function relativeInside(file: File, folderName: string): string {
  const parts = file.webkitRelativePath.split('/').filter(Boolean)
  return (parts[0] === folderName ? parts.slice(1) : parts).join('/') || file.name
}

/**
 * Lets buttons pick documents or a folder for a knowledge base. The desktop app
 * uses the system dialog (which returns real paths); the browser preview and Studio fall
 * back to hidden `<input type="file">` elements. Studio uploads what was picked (a folder as
 * its files) and passes the server's paths; the preview passes file names only.
 *
 * @param onPicked - Called with what was picked (nothing when the dialog is closed)
 * @param onError - Called when the picker cannot open
 * @param labels - Accessible labels for the file and folder inputs
 *
 * @example
 * const { pickFiles, pickerInputs } = useSourcePicker(addSources, showError, { files: 'Add files', folder: 'Add a folder' })
 */
export function useSourcePicker(
  onPicked: (picked: PickedSources) => void,
  onError: (pickError: unknown) => void,
  labels: { files: string; folder: string },
): SourcePicker {
  const fileInputRef = useRef<HTMLInputElement>(null)
  const folderInputRef = useRef<HTMLInputElement>(null)

  const pickFiles = () => {
    if (picksFilesInPage()) {
      fileInputRef.current?.click()
      return
    }
    pickKnowledgeFiles(labels.files)
      .then((paths) => {
        if (paths.length > 0) onPicked({ kind: 'file', locations: paths })
      })
      .catch(onError)
  }

  const pickFolder = () => {
    if (picksFilesInPage()) {
      folderInputRef.current?.click()
      return
    }
    pickKnowledgeFolder(labels.folder)
      .then((path) => {
        if (path) onPicked({ kind: 'folder', locations: [path] })
      })
      .catch(onError)
  }

  // `webkitdirectory` is not in React's input types.
  const folderInputAttributes = { webkitdirectory: '' } as Record<string, string>
  const pickerInputs = (
    <>
      <input
        ref={fileInputRef}
        type="file"
        multiple
        hidden
        accept={acceptedFileTypes}
        aria-label={labels.files}
        onChange={(event) => {
          const pickedFiles = Array.from(event.target.files ?? [])
          event.target.value = ''
          if (pickedFiles.length === 0) return
          uploadPicked(pickedFiles, null).then(onPicked).catch(onError)
        }}
      />
      <input
        ref={folderInputRef}
        type="file"
        hidden
        aria-label={labels.folder}
        {...folderInputAttributes}
        onChange={(event) => {
          const pickedFiles = Array.from(event.target.files ?? [])
          event.target.value = ''
          if (hostCan('fileUploads')) {
            // The documents of the folder go up into one folder on the server, which is the source.
            const documents = pickedFiles.filter(isSupportedDocument)
            const folderName = documents[0]?.webkitRelativePath.split('/')[0]
            if (documents.length === 0 || !folderName) return
            uploadPicked(documents, folderName).then(onPicked).catch(onError)
            return
          }
          const firstFile = pickedFiles[0]
          const folderName = firstFile?.webkitRelativePath.split('/')[0] || firstFile?.name
          if (folderName) onPicked({ kind: 'folder', locations: [folderName] })
        }}
      />
    </>
  )

  return { pickFiles, pickFolder, pickerInputs }
}
