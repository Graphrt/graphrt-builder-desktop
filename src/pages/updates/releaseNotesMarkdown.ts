/**
 * The Markdown of release notes (the CHANGELOG section on the GitHub release), parsed into
 * plain blocks and inline pieces that `ReleaseNotes.tsx` renders as React elements. The notes
 * come from the network, so nothing here is ever treated as HTML: `<script>` or `<img>` is
 * text, HTML comments are dropped, and only http / https links become links (the backend
 * checks again before the browser opens one).
 *
 * Supported: headings (`#` to `######`), paragraphs, bulleted and numbered lists (one level
 * of nesting), code blocks, **bold**, *italic* / _italic_, `code`, [links](https://…),
 * <https://…> and bare https://… addresses, and pull request numbers like (#248), which
 * link to this repository.
 */

/** Pull requests of the desktop app: `#248` in the notes links here. */
export const PULL_REQUEST_BASE_URL = 'https://github.com/Graphrt/graphrt-builder-desktop/pull/'

export type NotesInline =
  | { kind: 'text'; text: string }
  | { kind: 'strong'; children: NotesInline[] }
  | { kind: 'emphasis'; children: NotesInline[] }
  | { kind: 'code'; text: string }
  | { kind: 'link'; url: string; children: NotesInline[] }

export interface NotesListItem {
  content: NotesInline[]
  /** Items indented under this one. */
  children: NotesListItem[]
}

export type NotesBlock =
  | { kind: 'heading'; level: number; content: NotesInline[] }
  | { kind: 'paragraph'; content: NotesInline[] }
  | { kind: 'list'; ordered: boolean; start: number; items: NotesListItem[] }
  | { kind: 'code'; text: string }

/** Deeper nesting is flattened; release notes never need more and it bounds the work. */
const MAX_INLINE_DEPTH = 4
/** Longer notes are cut (with a note at the end); they come from the network. */
export const MAX_NOTES_LENGTH = 100_000

/**
 * Whether a link target may be shown as a link: `http` or `https` with a host, no user
 * name or password, no spaces.
 *
 * @example
 * isSafeNotesLink('https://github.com/Graphrt/graphrt-builder-desktop/pull/248') // true
 * isSafeNotesLink('javascript:alert(1)') // false
 */
export function isSafeNotesLink(url: string): boolean {
  if (url.length > 2048 || /[\s\u0000-\u001f\u007f]/.test(url)) return false
  let parsed: URL
  try {
    parsed = new URL(url)
  } catch {
    return false
  }
  return (parsed.protocol === 'https:' || parsed.protocol === 'http:') && parsed.hostname !== '' && parsed.username === '' && parsed.password === ''
}

// --- Inline ---------------------------------------------------------------------------------

const markdownLinkPattern = /^\[([^\]\n]{1,500})\]\(([^()\s]{1,2048})(?:\s+"[^"\n]*")?\)/
const autoLinkPattern = /^<(https?:\/\/[^\s<>]{1,2048})>/i
const bareUrlPattern = /^https?:\/\/[^\s<>()[\]]{1,2048}/i
const pullRequestPattern = /^#(\d{1,7})\b/
/** Characters that end a bare address but are rarely part of it. */
const trailingUrlPunctuation = /[.,;:!?'"]+$/

function pushText(pieces: NotesInline[], text: string): void {
  if (!text) return
  const last = pieces.at(-1)
  if (last?.kind === 'text') last.text += text
  else pieces.push({ kind: 'text', text })
}

function isWordCharacter(character: string | undefined): boolean {
  return character !== undefined && /[\p{L}\p{N}_]/u.test(character)
}

/** Index of the closing `marker` for an opening at `from`, or -1. The content may not start or end with a space. */
function findClosing(text: string, marker: string, from: number): number {
  const contentStart = from + marker.length
  if (contentStart >= text.length || /\s/.test(text[contentStart])) return -1
  let index = text.indexOf(marker, contentStart + 1)
  while (index !== -1) {
    if (!/\s/.test(text[index - 1])) return index
    index = text.indexOf(marker, index + 1)
  }
  return -1
}

/**
 * Inline pieces of one block's text.
 *
 * @example
 * parseNotesInline('**New** `code` (#248)')
 * // strong "New", text " ", code "code", text " (", link #248, text ")"
 */
export function parseNotesInline(text: string, depth = 0): NotesInline[] {
  const pieces: NotesInline[] = []
  let index = 0
  while (index < text.length) {
    const rest = text.slice(index)
    const character = text[index]
    const previous = index > 0 ? text[index - 1] : undefined

    if (character === '\\' && index + 1 < text.length && /[\\`*_[\]()#<>!-]/.test(text[index + 1])) {
      pushText(pieces, text[index + 1])
      index += 2
      continue
    }

    if (character === '`') {
      const fence = /^`+/.exec(rest)?.[0] ?? '`'
      const closing = text.indexOf(fence, index + fence.length)
      if (closing !== -1) {
        pieces.push({ kind: 'code', text: text.slice(index + fence.length, closing).trim() })
        index = closing + fence.length
        continue
      }
    }

    if (depth < MAX_INLINE_DEPTH && (rest.startsWith('**') || rest.startsWith('__')) && !(rest.startsWith('__') && isWordCharacter(previous))) {
      const marker = rest.slice(0, 2)
      const closing = findClosing(text, marker, index)
      if (closing !== -1) {
        pieces.push({ kind: 'strong', children: parseNotesInline(text.slice(index + 2, closing), depth + 1) })
        index = closing + 2
        continue
      }
    }

    if (depth < MAX_INLINE_DEPTH && (character === '*' || character === '_') && !(character === '_' && isWordCharacter(previous))) {
      const closing = findClosing(text, character, index)
      const closesAWord = closing !== -1 && !(character === '_' && isWordCharacter(text[closing + 1]))
      if (closesAWord) {
        pieces.push({ kind: 'emphasis', children: parseNotesInline(text.slice(index + 1, closing), depth + 1) })
        index = closing + 1
        continue
      }
    }

    if (character === '[') {
      const link = markdownLinkPattern.exec(rest)
      if (link) {
        const label = parseNotesInline(link[1], Math.max(depth, MAX_INLINE_DEPTH - 1))
        if (isSafeNotesLink(link[2])) pieces.push({ kind: 'link', url: link[2], children: label })
        else label.forEach((piece) => (piece.kind === 'text' ? pushText(pieces, piece.text) : pieces.push(piece)))
        index += link[0].length
        continue
      }
    }

    if (character === '<') {
      const autoLink = autoLinkPattern.exec(rest)
      if (autoLink && isSafeNotesLink(autoLink[1])) {
        pieces.push({ kind: 'link', url: autoLink[1], children: [{ kind: 'text', text: autoLink[1] }] })
        index += autoLink[0].length
        continue
      }
    }

    if ((character === 'h' || character === 'H') && !isWordCharacter(previous)) {
      const bareUrl = bareUrlPattern.exec(rest)?.[0].replace(trailingUrlPunctuation, '')
      if (bareUrl && isSafeNotesLink(bareUrl)) {
        pieces.push({ kind: 'link', url: bareUrl, children: [{ kind: 'text', text: bareUrl }] })
        index += bareUrl.length
        continue
      }
    }

    if (character === '#' && !isWordCharacter(previous)) {
      const pullRequest = pullRequestPattern.exec(rest)
      if (pullRequest) {
        pieces.push({ kind: 'link', url: `${PULL_REQUEST_BASE_URL}${pullRequest[1]}`, children: [{ kind: 'text', text: pullRequest[0] }] })
        index += pullRequest[0].length
        continue
      }
    }

    pushText(pieces, character)
    index += 1
  }
  return pieces
}

// --- Blocks ---------------------------------------------------------------------------------

const headingPattern = /^ {0,3}(#{1,6})\s+(.*?)\s*#*\s*$/
const listItemPattern = /^(\s*)([-*+]|\d{1,9}[.)])\s+(.*)$/
const fencePattern = /^ {0,3}(```|~~~)/
const rulePattern = /^ {0,3}([-*_])(?:\s*\1){2,}\s*$/

interface OpenList {
  ordered: boolean
  start: number
  items: NotesListItem[]
}

/** Spaces of indentation, a tab counting as four. */
function indentWidth(indent: string): number {
  return indent.replace(/\t/g, '    ').length
}

/**
 * Blocks of release notes, in order.
 *
 * @param markdown - The release notes (string)
 * @returns Blocks to render (NotesBlock[])
 */
export function parseReleaseNotes(markdown: string): NotesBlock[] {
  const isCut = markdown.length > MAX_NOTES_LENGTH
  const source = (isCut ? markdown.slice(0, MAX_NOTES_LENGTH) : markdown).replace(/\r\n?/g, '\n').replace(/<!--[\s\S]*?(?:-->|$)/g, '')
  const blocks: NotesBlock[] = []
  let paragraph: string[] = []
  // Widened on purpose: the closures below reassign it, which narrowing does not see.
  let list = null as OpenList | null
  /** Indentation of the open list's top-level items. */
  let listIndent = 0
  let codeLines: string[] | null = null
  let codeFence = ''
  let previousWasBlank = false

  const closeParagraph = () => {
    if (paragraph.length > 0) blocks.push({ kind: 'paragraph', content: parseNotesInline(paragraph.join(' ')) })
    paragraph = []
  }
  const closeList = () => {
    if (list) blocks.push({ kind: 'list', ordered: list.ordered, start: list.start, items: list.items })
    list = null
  }
  /** Adds text to the last item (top-level or nested), for a wrapped list line. */
  const continueLastItem = (text: string): boolean => {
    const lastItem = list?.items.at(-1)
    if (!lastItem) return false
    const target = lastItem.children.at(-1) ?? lastItem
    target.content = [...target.content, { kind: 'text', text: ' ' }, ...parseNotesInline(text)]
    return true
  }

  for (const line of source.split('\n')) {
    const isBlank = line.trim() === ''
    const followsBlank = previousWasBlank
    previousWasBlank = isBlank
    if (codeLines !== null) {
      if (line.trimStart().startsWith(codeFence)) {
        blocks.push({ kind: 'code', text: codeLines.join('\n') })
        codeLines = null
      } else {
        codeLines.push(line)
      }
      continue
    }
    const fence = fencePattern.exec(line)
    if (fence) {
      closeParagraph()
      closeList()
      codeFence = fence[1]
      codeLines = []
      continue
    }
    if (isBlank) {
      closeParagraph()
      continue
    }
    if (rulePattern.test(line)) {
      closeParagraph()
      closeList()
      continue
    }
    const heading = headingPattern.exec(line)
    if (heading) {
      closeParagraph()
      closeList()
      blocks.push({ kind: 'heading', level: heading[1].length, content: parseNotesInline(heading[2]) })
      continue
    }
    const listItem = listItemPattern.exec(line)
    if (listItem) {
      closeParagraph()
      const indent = indentWidth(listItem[1])
      const ordered = /\d/.test(listItem[2])
      const item: NotesListItem = { content: parseNotesInline(listItem[3]), children: [] }
      const currentList: OpenList | null = list
      const parentItem = currentList?.items.at(-1)
      if (currentList && parentItem && indent >= listIndent + 2) {
        parentItem.children.push(item)
        continue
      }
      if (!currentList || currentList.ordered !== ordered) {
        closeList()
        list = { ordered, start: ordered ? Number.parseInt(listItem[2], 10) : 1, items: [] }
        listIndent = indent
      }
      list?.items.push(item)
      continue
    }
    // A wrapped line right after a list item (or indented under it after a blank line) continues it.
    const isIndented = /^\s/.test(line)
    if (list && paragraph.length === 0 && (!followsBlank || isIndented) && continueLastItem(line.trim())) continue
    closeList()
    paragraph.push(line.trim())
  }
  if (codeLines !== null) blocks.push({ kind: 'code', text: codeLines.join('\n') })
  closeParagraph()
  closeList()
  if (isCut) blocks.push({ kind: 'paragraph', content: [{ kind: 'text', text: '…' }] })
  return blocks
}
