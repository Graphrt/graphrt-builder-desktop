import { useRef, type ReactElement } from 'react'
import { pathsOfPageFiles, picksFilesInPage } from '@/api/fileDrop'
import { hostCan } from '@/host'
import { pickKnowledgeFiles, pickKnowledgeFolder, SUPPORTED_KNOWLEDGE_EXTENSIONS } from '@/api/knowledge'
import type { KnowledgeSourceKind } from '@/api/knowledgeTypes'

/** Files or one folder chosen by the user. */
export interface PickedSources {
  kind: Extract<KnowledgeSourceKind, 'file' | 'folder'>
  /** Absolute paths in the desktop app; plain names in the browser preview. */
  locations: string[]
}

interface SourcePicker {
  pickFiles: () => void
  pickFolder: () => void
  /** Hidden inputs the browser preview needs; render once. */
  pickerInputs: ReactElement
}

const acceptedFileTypes = SUPPORTED_KNOWLEDGE_EXTENSIONS.map((extension) => `.${extension}`).join(',')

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
          pathsOfPageFiles(pickedFiles)
            .then((paths) => onPicked({ kind: 'file', locations: paths }))
            .catch(onError)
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
            // The server has no folder of the person: the folder's documents become files.
            const documents = pickedFiles.filter((file) => SUPPORTED_KNOWLEDGE_EXTENSIONS.some((extension) => file.name.toLowerCase().endsWith(`.${extension}`)))
            if (documents.length === 0) return
            pathsOfPageFiles(documents)
              .then((paths) => onPicked({ kind: 'file', locations: paths }))
              .catch(onError)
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
