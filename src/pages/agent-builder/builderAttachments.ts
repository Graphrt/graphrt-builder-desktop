import { useCallback, useEffect, useRef, useState, type ChangeEvent, type ClipboardEvent, type RefObject } from 'react'
import { inspectBuilderAttachments } from '@/api/builder'
import { pathsOfPageFiles, pickFilePaths, picksFilesInPage } from '@/api/fileDrop'
import type { ChatAttachmentKind, ChatAttachments, ChatFileOutcome, PastedPicture } from '@/api/types'
import type { FileDropAccept } from '@/components/fileDrop'
import { documentFileExtensions, exampleFileExtensions } from '@/pages/new-agent/attachedFiles'
import { messages } from '@/i18n'
import { toError } from '@/lib/errors'

/**
 * Files and pictures attached to a message of the builder chat. The kinds are the ones New agent
 * takes (documents and spreadsheets, `attachedFiles.ts`) plus pictures; the backend checks the
 * content and the builder's model (`agent_builder::chat_files`), so a refusal shows when the file
 * is added and nothing is lost quietly.
 */

/** Pictures the builder can look at. */
export const pictureFileExtensions = ['png', 'jpg', 'jpeg', 'gif', 'webp'] as const

/**
 * What the chat takes. Excel without a table the knowledge index reads (`xls`, `xlsm`) and
 * Parquet are left out: they are example input for a new agent only.
 */
export const builderChatExtensions = [...documentFileExtensions, ...exampleFileExtensions.filter((extension) => !['xls', 'xlsm', 'parquet'].includes(extension)), ...pictureFileExtensions] as const

export const builderChatDropAccept: FileDropAccept = { files: true, folders: false, extensions: builderChatExtensions }

/** Most files one message takes (the backend refuses more). */
export const maxFilesPerMessage = 8

/** One file waiting to be sent with the next message. */
export interface BuilderAttachment {
  id: string
  name: string
  kind: ChatAttachmentKind
  sizeBytes: number
  /** A small copy of a picture, as a data URL. */
  thumbnail: string | null
  /** What goes to the backend when the message is sent. */
  source: { type: 'path'; path: string } | { type: 'pasted'; picture: PastedPicture }
}

/** What a chip shows of a file, before the message is sent and after. */
export interface FileChipData {
  name: string
  kind: ChatAttachmentKind
  sizeBytes?: number
  thumbnail?: string | null
}

/** The files of a message as the backend takes them. */
export function attachmentsRequest(items: readonly BuilderAttachment[]): ChatAttachments {
  const paths: string[] = []
  const pastedPictures: PastedPicture[] = []
  for (const item of items) {
    if (item.source.type === 'path') paths.push(item.source.path)
    else pastedPictures.push(item.source.picture)
  }
  return { paths, pastedPictures }
}

/** What a chip shows of the files of a message that was sent. */
export function chipsOf(items: readonly BuilderAttachment[]): FileChipData[] {
  return items.map(({ name, kind, sizeBytes, thumbnail }) => ({ name, kind, sizeBytes, thumbnail }))
}

/** The sentence for a file the backend refused, in the person's language. */
export function describeRefusal(outcome: ChatFileOutcome): string {
  const t = messages().builder.attachments
  if (outcome.problem === 'model_sees_no_pictures') return t.modelSeesNoPictures(outcome.name, outcome.model ?? '')
  return t.notAttached(outcome.name, t.problems[outcome.problem ?? 'unreadable'])
}

/** A picture in the clipboard, when the clipboard holds a picture and no text (a screenshot). */
export function pastedImageFiles(clipboard: DataTransfer | null): File[] {
  if (!clipboard) return []
  const hasText = Array.from(clipboard.types ?? []).includes('text/plain')
  if (hasText) return []
  return Array.from(clipboard.files ?? []).filter((file) => file.type.startsWith('image/'))
}

/**
 * Pictures in the clipboard read with the async clipboard API. The paste event of some webviews
 * (WebKitGTK, the Linux desktop app) carries no data for a copied picture, while this call sees it.
 * Resolves to none when the API is missing, the clipboard holds no picture or reading is refused.
 */
export async function readClipboardImages(): Promise<File[]> {
  if (typeof navigator === 'undefined' || typeof navigator.clipboard?.read !== 'function') return []
  try {
    const files: File[] = []
    for (const entry of await navigator.clipboard.read()) {
      const imageType = entry.types.find((type) => type.startsWith('image/'))
      if (imageType) files.push(new File([await entry.getType(imageType)], 'image', { type: imageType }))
    }
    return files
  } catch {
    return []
  }
}

async function toBase64(file: File): Promise<string> {
  const bytes = new Uint8Array(await file.arrayBuffer())
  let binary = ''
  const chunk = 0x8000
  for (let offset = 0; offset < bytes.length; offset += chunk) binary += String.fromCharCode(...bytes.subarray(offset, offset + chunk))
  return btoa(binary)
}

function pastedName(file: File, index: number, total: number): string {
  const extension = file.type.split('/')[1]?.replace('jpeg', 'jpg').replace(/[^a-z0-9].*$/, '') || 'png'
  const base = messages().builder.attachments.pastedPictureName
  return `${total > 1 ? `${base} ${index + 1}` : base}.${extension}`
}

/** The files waiting to be sent with the next message of the chat, and how to change them. */
export interface BuilderAttachments {
  items: BuilderAttachment[]
  /** Lines under the composer: why files were refused, or what went wrong. */
  notices: string[]
  /** Files are being checked; sending waits for it. */
  isChecking: boolean
  /** Opens the file picker (the page's file input in the browser preview and Studio). */
  choose: () => void
  /** Adds files by path (a drop, or the system picker). */
  addPaths: (paths: string[]) => void
  /** Adds pictures from a paste. */
  addPastedFiles: (files: File[]) => void
  /** `onPaste` of the message box: takes a pasted picture, leaves pasted text alone. */
  handlePaste: (event: ClipboardEvent<HTMLElement>) => void
  remove: (id: string) => void
  /** Empties the list for sending and returns what was in it. */
  takeForSending: () => BuilderAttachment[]
  /** Props for the hidden file input that serves the browser preview and Studio. */
  browserInput: { ref: RefObject<HTMLInputElement | null>; onChange: (event: ChangeEvent<HTMLInputElement>) => void }
}

/**
 * The attachments of the builder chat's message box. Adding a file asks the backend to check it
 * (kind, size, the builder's model for a picture) and shows the result at once; nothing is read
 * here. The list starts empty again for each message.
 *
 * @param agentId - The agent being built; another agent starts with no files (string)
 */
export function useBuilderAttachments(agentId: string | null): BuilderAttachments {
  const [items, setItems] = useState<BuilderAttachment[]>([])
  const [notices, setNotices] = useState<string[]>([])
  const [checking, setChecking] = useState(0)
  const itemsRef = useRef(items)
  itemsRef.current = items
  const browserInputRef = useRef<HTMLInputElement>(null)
  const nextId = useRef(1)

  // Another agent starts with no files. The agent arriving while the page loads (null, then its
  // id) is not another agent: files picked meanwhile stay. Compared with the last agent that was
  // known, so A, null while B loads, then B still starts B empty.
  const lastAgentIdRef = useRef(agentId)
  useEffect(() => {
    if (agentId === null) return
    const lastAgentId = lastAgentIdRef.current
    lastAgentIdRef.current = agentId
    if (lastAgentId === null || lastAgentId === agentId) return
    setItems([])
    setNotices([])
  }, [agentId])

  const check = useCallback(async (request: ChatAttachments, pasted: PastedPicture[] = []) => {
    setChecking((count) => count + 1)
    try {
      const outcomes = await inspectBuilderAttachments(request, itemsRef.current.length)
      const sources: BuilderAttachment['source'][] = [...request.paths.map((path) => ({ type: 'path' as const, path })), ...pasted.map((picture) => ({ type: 'pasted' as const, picture }))]
      const added: BuilderAttachment[] = []
      const refused: string[] = []
      outcomes.forEach((outcome, index) => {
        const source = sources[index]
        if (outcome.problem || !outcome.kind || !source) {
          refused.push(describeRefusal(outcome))
          return
        }
        added.push({ id: `file-${nextId.current++}`, name: outcome.name, kind: outcome.kind, sizeBytes: outcome.sizeBytes, thumbnail: outcome.thumbnail, source })
      })
      setItems((current) => {
        const known = new Set(current.map((item) => (item.source.type === 'path' ? item.source.path : null)))
        return [...current, ...added.filter((item) => item.source.type !== 'path' || !known.has(item.source.path))]
      })
      setNotices(refused)
    } catch (rawError) {
      setNotices([messages().builder.attachments.couldNotCheck(toError(rawError).message)])
    } finally {
      setChecking((count) => count - 1)
    }
  }, [])

  const addPaths = useCallback(
    (paths: string[]) => {
      const fresh = paths.filter((path) => !itemsRef.current.some((item) => item.source.type === 'path' && item.source.path === path))
      if (fresh.length === 0) return
      void check({ paths: fresh, pastedPictures: [] })
    },
    [check],
  )

  const addPastedFiles = useCallback(
    (files: File[]) => {
      if (files.length === 0) return
      Promise.all(files.map(async (file, index) => ({ name: pastedName(file, index, files.length), dataBase64: await toBase64(file) })))
        .then((pictures) => check({ paths: [], pastedPictures: pictures }, pictures))
        .catch((rawError: unknown) => setNotices([messages().builder.attachments.couldNotCheck(toError(rawError).message)]))
    },
    [check],
  )

  const handlePaste = useCallback(
    (event: ClipboardEvent<HTMLElement>) => {
      const clipboard = event.clipboardData
      const files = pastedImageFiles(clipboard)
      if (files.length > 0) {
        event.preventDefault()
        addPastedFiles(files)
        return
      }
      // Text is pasted as usual. A paste that carries nothing at all may still hold a picture the event did not hand over.
      if (Array.from(clipboard?.types ?? []).includes('text/plain')) return
      void readClipboardImages().then(addPastedFiles)
    },
    [addPastedFiles],
  )

  const choose = useCallback(() => {
    if (picksFilesInPage()) {
      browserInputRef.current?.click()
      return
    }
    pickFilePaths(messages().builder.attachments.chooseTitle, true)
      .then(addPaths)
      .catch((rawError: unknown) => setNotices([messages().builder.attachments.couldNotOpenPicker(toError(rawError).message)]))
  }, [addPaths])

  const onBrowserInputChange = useCallback(
    (event: ChangeEvent<HTMLInputElement>) => {
      const pickedFiles = Array.from(event.target.files ?? [])
      event.target.value = ''
      pathsOfPageFiles(pickedFiles)
        .then(addPaths)
        .catch((rawError: unknown) => setNotices([messages().platform.couldNotUploadFiles(toError(rawError).message)]))
    },
    [addPaths],
  )

  const remove = useCallback((id: string) => {
    setItems((current) => current.filter((item) => item.id !== id))
    setNotices([])
  }, [])

  const takeForSending = useCallback(() => {
    const taken = itemsRef.current
    itemsRef.current = []
    setItems([])
    setNotices([])
    return taken
  }, [])

  return { items, notices, isChecking: checking > 0, choose, addPaths, addPastedFiles, handlePaste, remove, takeForSending, browserInput: { ref: browserInputRef, onChange: onBrowserInputChange } }
}
