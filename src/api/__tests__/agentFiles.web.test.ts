import { afterEach, describe, expect, it, vi } from 'vitest'
import { setHostKindForTests, webHost } from '@/host'
import { pickChatAttachments, saveAgentFile } from '../agentFiles'
import { choosePageFiles } from '../fileDrop'

afterEach(() => {
  setHostKindForTests(null)
  vi.restoreAllMocks()
  document.body.innerHTML = ''
})

/** Answers the file input the next pick opens with `files` (or a cancel when empty). */
function answerNextPick(files: File[]) {
  vi.spyOn(HTMLInputElement.prototype, 'click').mockImplementation(function (this: HTMLInputElement) {
    if (files.length === 0) {
      this.dispatchEvent(new Event('cancel'))
      return
    }
    Object.defineProperty(this, 'files', { value: files })
    this.dispatchEvent(new Event('change'))
  })
}

describe('chat files in Graphrt Studio', () => {
  it('picks files in the browser, uploads them and attaches the uploads', async () => {
    setHostKindForTests('web')
    const picked = [new File(['%PDF'], 'brief.pdf')]
    answerNextPick(picked)
    const upload = vi.spyOn(webHost.files, 'upload').mockResolvedValue(['uploads/s1/brief.pdf'])
    const invoke = vi.spyOn(webHost, 'invoke').mockResolvedValue([{ card: null, refusal: null }])
    await pickChatAttachments('c1', 'Attach', 2, true)
    expect(upload).toHaveBeenCalledWith(picked)
    expect(invoke).toHaveBeenCalledWith('attach_dropped_chat_files', { conversationId: 'c1', paths: ['uploads/s1/brief.pdf'], alreadyAttached: 2, asOwner: true })
    expect(document.querySelector('input[type=file]')).toBeNull()
  })

  it('attaches nothing when the picker is closed', async () => {
    setHostKindForTests('web')
    answerNextPick([])
    const invoke = vi.spyOn(webHost, 'invoke')
    await expect(pickChatAttachments('c1', 'Attach', 0)).resolves.toEqual([])
    expect(invoke).not.toHaveBeenCalled()
  })

  it('downloads a saved file from the session download folder', async () => {
    setHostKindForTests('web')
    vi.spyOn(webHost, 'invoke').mockResolvedValue({ saved: true, fileName: 'deck.pptx' })
    const download = vi.spyOn(webHost.files, 'download').mockResolvedValue()
    await expect(saveAgentFile('a1', 'ref-1', 'Save')).resolves.toEqual({ saved: true, fileName: 'deck.pptx' })
    expect(download).toHaveBeenCalledWith('downloads/deck.pptx')
  })

  it('downloads nothing when the server saved nothing', async () => {
    setHostKindForTests('web')
    vi.spyOn(webHost, 'invoke').mockResolvedValue({ saved: false, fileName: null })
    const download = vi.spyOn(webHost.files, 'download')
    await saveAgentFile('a1', 'ref-1', 'Save')
    expect(download).not.toHaveBeenCalled()
  })

  it('lets the picker take one file or several', async () => {
    answerNextPick([new File(['a'], 'a.txt')])
    const files = await choosePageFiles(false)
    expect(files.map((file) => file.name)).toEqual(['a.txt'])
  })
})
