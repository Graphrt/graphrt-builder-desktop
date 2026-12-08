import type { ChatAttachmentNote, ChatAttachments, ChatFileOutcome } from '../types'

/** What the browser preview's builder takes (the real backend decides from the file's content; keep in step with `agent_builder::chat_files`). */
const documentExtensions = ['pdf', 'docx', 'md', 'markdown', 'txt', 'text', 'xlsx', 'csv', 'tsv', 'pptx']
const pictureExtensions = ['png', 'jpg', 'jpeg', 'gif', 'webp']
const maxFilesPerMessage = 8
const maxPicturesPerMessage = 4

function nameOf(path: string): string {
  return path.split(/[\\/]/).filter(Boolean).pop() ?? path
}

function extensionOf(name: string): string {
  return name.split('.').pop()?.toLowerCase() ?? ''
}

/** The sample model's name; it looks at pictures unless a test says otherwise (`setSampleBuilderSeesPictures`). */
export const sampleBuilderModel = 'gpt-4o-mini'
let builderSeesPictures = true

/** Makes the sample builder's model unable to look at pictures (or able again), for tests. */
export function setSampleBuilderSeesPictures(sees: boolean): void {
  builderSeesPictures = sees
}

function outcomeFor(name: string, kind: 'picture' | 'document' | null, problem: ChatFileOutcome['problem'], model: string | null = null): ChatFileOutcome {
  return { name, kind, sizeBytes: 0, thumbnail: null, problem, model }
}

/**
 * The browser preview's stand-in for `inspect_builder_attachments`: kinds from the file's
 * extension, the same limits as the desktop backend, nothing is read.
 */
export function inspectSampleAttachments(attachments: ChatAttachments, alreadyAttached: number): ChatFileOutcome[] {
  const names = [...attachments.paths.map(nameOf), ...attachments.pastedPictures.map((picture) => nameOf(picture.name))]
  let files = alreadyAttached
  let pictures = 0
  return names.map((name) => {
    const extension = extensionOf(name)
    const isPicture = pictureExtensions.includes(extension)
    if (!isPicture && !documentExtensions.includes(extension)) return outcomeFor(name, null, 'unsupported_kind')
    if (isPicture && !builderSeesPictures) return outcomeFor(name, null, 'model_sees_no_pictures', sampleBuilderModel)
    if (files >= maxFilesPerMessage) return outcomeFor(name, null, 'too_many')
    if (isPicture && pictures >= maxPicturesPerMessage) return outcomeFor(name, null, 'too_many_pictures')
    files += 1
    pictures += isPicture ? 1 : 0
    return outcomeFor(name, isPicture ? 'picture' : 'document', null)
  })
}

/** The names the sample chat saves with a request. */
export function sampleAttachmentNotes(attachments: ChatAttachments | undefined): ChatAttachmentNote[] {
  if (!attachments) return []
  return [...attachments.paths.map(nameOf), ...attachments.pastedPictures.map((picture) => nameOf(picture.name))].map((name) => ({
    name,
    kind: pictureExtensions.includes(extensionOf(name)) ? 'picture' : 'document',
  }))
}
