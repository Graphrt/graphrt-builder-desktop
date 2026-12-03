import { isSafeNotesLink, MAX_NOTES_LENGTH, parseNotesInline, parseReleaseNotes, PULL_REQUEST_BASE_URL, type NotesBlock, type NotesInline } from './releaseNotesMarkdown'

/** The text a reader sees, links marked as [text](url). */
function plain(pieces: NotesInline[]): string {
  return pieces
    .map((piece) => {
      switch (piece.kind) {
        case 'text':
        case 'code':
          return piece.text
        case 'strong':
        case 'emphasis':
          return plain(piece.children)
        case 'link':
          return `[${plain(piece.children)}](${piece.url})`
      }
    })
    .join('')
}

function allLinks(blocks: NotesBlock[]): string[] {
  const urls: string[] = []
  const visit = (pieces: NotesInline[]) =>
    pieces.forEach((piece) => {
      if (piece.kind === 'link') urls.push(piece.url)
      if (piece.kind === 'strong' || piece.kind === 'emphasis' || piece.kind === 'link') visit(piece.children)
    })
  for (const block of blocks) {
    if (block.kind === 'heading' || block.kind === 'paragraph') visit(block.content)
    if (block.kind === 'list') block.items.forEach((item) => [item, ...item.children].forEach((entry) => visit(entry.content)))
  }
  return urls
}

const changelogSection = `The app and Put it online run graphrt 0.11.0.

### Added

- **The builder speaks your language**: a job written in Indonesian gets replies in Indonesian (technical names such as \`WEBSITE_URL\` stay as they are). (#248)
- **Plugins built for each computer**: one build per platform,
  checked like every plugin download (#242).

### Fixed

- AI steps switch even when the main model has its own settings (graphrt#265).
`

describe('parseReleaseNotes', () => {
  it('turns a CHANGELOG section into headings, paragraphs and list items', () => {
    const blocks = parseReleaseNotes(changelogSection)
    expect(blocks.map((block) => block.kind)).toEqual(['paragraph', 'heading', 'list', 'heading', 'list'])
    const added = blocks[1]
    expect(added).toMatchObject({ kind: 'heading', level: 3 })
    const list = blocks[2]
    if (list.kind !== 'list') throw new Error('expected a list')
    expect(list.items).toHaveLength(2)
    const first = list.items[0].content
    expect(first[0]).toEqual({ kind: 'strong', children: [{ kind: 'text', text: 'The builder speaks your language' }] })
    expect(first).toContainEqual({ kind: 'code', text: 'WEBSITE_URL' })
    expect(plain(first)).toContain(`([#248](${PULL_REQUEST_BASE_URL}248))`)
    // The wrapped line belongs to the item it continues.
    expect(plain(list.items[1].content)).toBe(`Plugins built for each computer: one build per platform, checked like every plugin download ([#242](${PULL_REQUEST_BASE_URL}242)).`)
  })

  it('leaves no Markdown markers in what is shown', () => {
    const shown = parseReleaseNotes(changelogSection)
      .map((block) => (block.kind === 'list' ? block.items.map((item) => plain(item.content)).join(' ') : block.kind === 'code' ? block.text : plain(block.content)))
      .join(' ')
    expect(shown).not.toMatch(/###|\*\*|`/)
  })

  it('keeps runtime references like graphrt#265 as text', () => {
    const blocks = parseReleaseNotes('- fixed (graphrt#265)')
    expect(allLinks(blocks)).toEqual([])
  })

  it('nests indented items under the item above', () => {
    const blocks = parseReleaseNotes('- Parent\n  - Child one\n  - Child two\n- Next')
    expect(blocks).toHaveLength(1)
    const list = blocks[0]
    if (list.kind !== 'list') throw new Error('expected a list')
    expect(list.items.map((item) => plain(item.content))).toEqual(['Parent', 'Next'])
    expect(list.items[0].children.map((item) => plain(item.content))).toEqual(['Child one', 'Child two'])
  })

  it('reads numbered lists, code blocks and rules', () => {
    const blocks = parseReleaseNotes('3. Third\n4. Fourth\n\n---\n\n```\nnpm i <x>\n```')
    expect(blocks[0]).toMatchObject({ kind: 'list', ordered: true, start: 3 })
    expect(blocks[1]).toEqual({ kind: 'code', text: 'npm i <x>' })
    expect(blocks).toHaveLength(2)
  })

  it('ends a list at a paragraph after a blank line', () => {
    const blocks = parseReleaseNotes('- Item\n\nAfterwards.')
    expect(blocks.map((block) => block.kind)).toEqual(['list', 'paragraph'])
  })

  it('never treats HTML as markup and drops HTML comments', () => {
    const blocks = parseReleaseNotes('<script>alert(1)</script>\n<img src=x onerror="alert(1)">\n<!-- hidden\nnote -->Visible')
    expect(blocks).toHaveLength(1)
    const paragraph = blocks[0]
    if (paragraph.kind !== 'paragraph') throw new Error('expected a paragraph')
    expect(plain(paragraph.content)).toBe('<script>alert(1)</script> <img src=x onerror="alert(1)"> Visible')
    expect(paragraph.content.every((piece) => piece.kind === 'text')).toBe(true)
  })

  it('cuts very long notes', () => {
    const blocks = parseReleaseNotes(`${'a'.repeat(MAX_NOTES_LENGTH)}tail`)
    expect(blocks.at(-1)).toEqual({ kind: 'paragraph', content: [{ kind: 'text', text: '…' }] })
  })
})

describe('parseNotesInline', () => {
  it('links only http and https targets; others stay as their label', () => {
    const pieces = parseNotesInline(
      '[ok](https://keepachangelog.com/en/1.1.0/) [js](javascript:alert(1)) [data](data:text/html,x) [file](file:///etc/passwd) [rel](docs/teams.md)',
    )
    expect(pieces.filter((piece) => piece.kind === 'link')).toEqual([
      { kind: 'link', url: 'https://keepachangelog.com/en/1.1.0/', children: [{ kind: 'text', text: 'ok' }] },
    ])
    // Shown as harmless text, never as a link.
    expect(plain(pieces)).toContain('[js](javascript:alert(1)) data file rel')
    expect(parseNotesInline('[js](javascript:alert)')).toEqual([{ kind: 'text', text: 'js' }])
  })

  it('links <https://…> and bare addresses without trailing punctuation', () => {
    const pieces = parseNotesInline('See <https://a.example/x> and https://github.com/Graphrt/graphrt-builder-desktop/compare/v0.3.0...v0.3.1.')
    expect(pieces.filter((piece) => piece.kind === 'link').map((piece) => (piece.kind === 'link' ? piece.url : ''))).toEqual([
      'https://a.example/x',
      'https://github.com/Graphrt/graphrt-builder-desktop/compare/v0.3.0...v0.3.1',
    ])
    expect(plain(pieces).endsWith('.')).toBe(true)
  })

  it('keeps snake_case names and lone stars as text', () => {
    expect(parseNotesInline('graphrt_core and tauri_plugin_updater')).toEqual([{ kind: 'text', text: 'graphrt_core and tauri_plugin_updater' }])
    expect(parseNotesInline('2 * 3 * 4')).toEqual([{ kind: 'text', text: '2 * 3 * 4' }])
  })

  it('reads italic and bold with links inside', () => {
    const pieces = parseNotesInline('*From GitHub* and **see [docs](https://example.com)**')
    expect(pieces[0]).toEqual({ kind: 'emphasis', children: [{ kind: 'text', text: 'From GitHub' }] })
    expect(pieces[2]).toEqual({
      kind: 'strong',
      children: [
        { kind: 'text', text: 'see ' },
        { kind: 'link', url: 'https://example.com', children: [{ kind: 'text', text: 'docs' }] },
      ],
    })
  })

  it('does not recurse without bound on deeply nested markers', () => {
    const nested = `${'**_'.repeat(50)}x${'_**'.repeat(50)}`
    expect(plain(parseNotesInline(nested))).toContain('x')
  })
})

describe('isSafeNotesLink', () => {
  it.each([
    ['https://github.com/Graphrt/graphrt-builder-desktop/pull/248', true],
    ['http://example.com/', true],
    ['javascript:alert(1)', false],
    ['JavaScript:alert(1)', false],
    [' https://example.com', false],
    ['https://user:pass@example.com', false],
    ['vbscript:x', false],
    ['data:text/html,x', false],
    ['//example.com', false],
    ['mailto:a@example.com', false],
  ])('%s → %s', (url, expected) => {
    expect(isSafeNotesLink(url)).toBe(expected)
  })
})
