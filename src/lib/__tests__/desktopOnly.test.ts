import { desktopOnlyReasonHere } from '@/lib/desktopOnly'
import { setHostKindForTests } from '@/host'

afterEach(() => setHostKindForTests(null))

describe('desktopOnlyReasonHere', () => {
  const marked = { desktopOnly: 'Reads files on your own computer, which a server cannot see.' }

  it('gives the reason in Studio, where the plugin cannot run', () => {
    setHostKindForTests('web')
    expect(desktopOnlyReasonHere(marked)).toBe(marked.desktopOnly)
  })

  it('ignores the mark in the desktop app, which is the computer the plugin needs', () => {
    setHostKindForTests('tauri')
    expect(desktopOnlyReasonHere(marked)).toBeNull()
  })

  it('has nothing to say about a plugin that runs everywhere or a blank reason', () => {
    setHostKindForTests('web')
    expect(desktopOnlyReasonHere({})).toBeNull()
    expect(desktopOnlyReasonHere({ desktopOnly: null })).toBeNull()
    expect(desktopOnlyReasonHere({ desktopOnly: '   ' })).toBeNull()
  })
})
