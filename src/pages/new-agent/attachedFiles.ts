import { useCallback, useEffect, useRef, useState, type ChangeEvent } from 'react'
import { suggestFileRoles } from '@/api/builder'
import { pathsOfPageFiles, pickFilePaths, picksFilesInPage } from '@/api/fileDrop'
import type { BuildRequest, FileRole, FileRoleReason } from '@/api/types'
import type { FileDropAccept } from '@/components/fileDrop'
import { messages } from '@/i18n'
import { toError } from '@/lib/errors'

/** File types the builder reads the structure of (keep in sync with `agent_builder::file_structure`). */
export const exampleFileExtensions = ['xlsx', 'xlsm', 'xls', 'csv', 'tsv', 'parquet', 'pptx'] as const

/** Documents that can be background for the builder or knowledge for the agent (`agent_builder::file_roles`). */
export const documentFileExtensions = ['pdf', 'docx', 'md', 'txt'] as const

/** Text files that are background or knowledge too: a JSON sample, a web page, a config (`agent_builder::file_roles`). */
export const textFileExtensions = ['json', 'html', 'htm', 'yaml', 'yml', 'xml'] as const

/** Text files that are only background for the builder: a SQL schema is not something to look things up in. */
export const backgroundOnlyExtensions = ['sql'] as const

/** Everything the New agent page takes; each file then gets one of three roles. */
export const attachableExtensions = [
  ...exampleFileExtensions,
  ...documentFileExtensions,
  ...textFileExtensions,
  ...backgroundOnlyExtensions,
] as const

/** Most files one build takes in all (the backend limits each role as well). */
export const maxAttachedFiles = 10

export const attachFileDropAccept: FileDropAccept = { files: true, folders: false, extensions: attachableExtensions }

/** One attached file and what it is for. */
export interface AttachedFile {
  path: string
  /** What it is for; null until the builder answers or the person chooses (the person is asked then). */
  role: FileRole | null
  /** The person picked the role, so a new description never changes it. */
  isChosenByPerson: boolean
  /** Why the builder picked the role, or why it asks. */
  reason: FileRoleReason | null
  /** The roles this file's type may have. */
  allowed: FileRole[]
  /** The builder has not answered yet. */
  isChecking: boolean
}

/** Roles by file type, for a file the builder could not be asked about. Keep in sync with `file_roles::allowed_roles`. */
export function allowedRolesOf(path: string): FileRole[] {
  const extension = path.split('.').pop()?.toLowerCase() ?? ''
  const roles: FileRole[] = []
  if ((exampleFileExtensions as readonly string[]).includes(extension)) roles.push('example')
  if (['pptx', ...documentFileExtensions, ...textFileExtensions, ...backgroundOnlyExtensions].includes(extension)) {
    roles.push('context')
  }
  if (['xlsx', 'csv', 'tsv', 'pptx', ...documentFileExtensions, ...textFileExtensions].includes(extension)) {
    roles.push('knowledge')
  }
  // The result of an example may be a table, a document, a deck or JSON (not the old Excel formats).
  if (['xlsx', 'csv', 'tsv', 'pptx', 'json', ...documentFileExtensions].includes(extension)) roles.push('expected')
  return roles
}

/** The files of each role, as the build request carries them. */
export function fileFieldsOf(files: readonly AttachedFile[]): Pick<BuildRequest, 'exampleFiles' | 'contextFiles' | 'knowledgeFiles' | 'expectedFiles'> {
  const pathsOf = (role: FileRole) => files.filter((file) => file.role === role).map((file) => file.path)
  const fields: Pick<BuildRequest, 'exampleFiles' | 'contextFiles' | 'knowledgeFiles' | 'expectedFiles'> = {}
  if (pathsOf('example').length > 0) fields.exampleFiles = pathsOf('example')
  if (pathsOf('context').length > 0) fields.contextFiles = pathsOf('context')
  if (pathsOf('knowledge').length > 0) fields.knowledgeFiles = pathsOf('knowledge')
  if (pathsOf('expected').length > 0) fields.expectedFiles = pathsOf('expected')
  return fields
}

/** Files that still need a role: the build waits for the person's answer. */
export function filesWaitingForRole(files: readonly AttachedFile[]): AttachedFile[] {
  return files.filter((file) => file.role === null || file.isChecking)
}

const decideDelayMs = 450

export interface AttachedFiles {
  files: AttachedFile[]
  addPaths: (paths: string[]) => void
  remove: (path: string) => void
  setRole: (path: string, role: FileRole) => void
  /** Opens the picker (the page's file input in the browser preview and Studio). */
  choose: () => void
  /** What went wrong with the last pick, drop or upload; null otherwise. */
  notice: string | null
  /** Props for the hidden file input that serves the browser preview and Studio. */
  browserInput: { ref: React.RefObject<HTMLInputElement | null>; onChange: (event: ChangeEvent<HTMLInputElement>) => void }
}

/**
 * The files attached to a new agent and the role of each. The builder decides a role from the
 * file's type, its name and `description` (it answers again a moment after the description
 * changes, never for a role the person chose) and says why; when it cannot tell the role is null
 * and the person is asked. Nothing is read or sent here: the files only become paths in the build request.
 *
 * @param description - The job as written so far (string)
 */
export function useAttachedFiles(description: string): AttachedFiles {
  const [files, setFiles] = useState<AttachedFile[]>([])
  const [notice, setNotice] = useState<string | null>(null)
  const browserInputRef = useRef<HTMLInputElement>(null)
  const latestRequest = useRef(0)

  const addPaths = useCallback((newPaths: string[]) => {
    if (newPaths.length === 0) return
    setNotice(null)
    setFiles((current) => {
      const fresh = newPaths.filter((path) => !current.some((file) => file.path === path))
      const added = fresh.map<AttachedFile>((path) => ({ path, role: null, isChosenByPerson: false, reason: null, allowed: allowedRolesOf(path), isChecking: true }))
      const merged = [...current, ...added]
      if (merged.length > maxAttachedFiles) setNotice(messages().newAgent.attachFiles.tooMany(maxAttachedFiles))
      return merged.slice(0, maxAttachedFiles)
    })
  }, [])

  // Ask the builder about every file whose role the person has not chosen, again when the description changes.
  const undecidedPaths = files.filter((file) => !file.isChosenByPerson).map((file) => file.path)
  const undecidedKey = undecidedPaths.join('\n')
  useEffect(() => {
    if (undecidedKey === '') return
    const paths = undecidedKey.split('\n')
    const requestNumber = ++latestRequest.current
    const timer = setTimeout(() => {
      suggestFileRoles(description, paths)
        .then((suggestions) => {
          if (requestNumber !== latestRequest.current) return
          setFiles((current) =>
            current.map((file) => {
              const suggestion = suggestions.find((candidate) => candidate.path === file.path)
              if (!suggestion || file.isChosenByPerson) return file
              return { ...file, role: suggestion.role, reason: suggestion.reason, allowed: suggestion.allowed, isChecking: false }
            }),
          )
        })
        .catch(() => {
          // The builder could not be asked: the person chooses, from what the file's type allows.
          if (requestNumber !== latestRequest.current) return
          setFiles((current) => current.map((file) => (file.isChosenByPerson ? file : { ...file, role: null, reason: 'unclear', isChecking: false })))
        })
    }, decideDelayMs)
    return () => clearTimeout(timer)
  }, [description, undecidedKey])

  const choose = useCallback(() => {
    if (picksFilesInPage()) {
      browserInputRef.current?.click()
      return
    }
    pickFilePaths(messages().newAgent.attachFiles.chooseTitle, true)
      .then(addPaths)
      .catch((error: unknown) => setNotice(messages().newAgent.attachFiles.couldNotOpenPicker(toError(error).message)))
  }, [addPaths])

  const onBrowserInputChange = useCallback(
    (event: ChangeEvent<HTMLInputElement>) => {
      const pickedFiles = Array.from(event.target.files ?? [])
      event.target.value = ''
      pathsOfPageFiles(pickedFiles)
        .then(addPaths)
        .catch((error: unknown) => setNotice(messages().platform.couldNotUploadFiles(toError(error).message)))
    },
    [addPaths],
  )

  return {
    files,
    addPaths,
    remove: (path) => setFiles((current) => current.filter((file) => file.path !== path)),
    setRole: (path, role) => setFiles((current) => current.map((file) => (file.path === path ? { ...file, role, isChosenByPerson: true, isChecking: false } : file))),
    choose,
    notice,
    browserInput: { ref: browserInputRef, onChange: onBrowserInputChange },
  }
}
