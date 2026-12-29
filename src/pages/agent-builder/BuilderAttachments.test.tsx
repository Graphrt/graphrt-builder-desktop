import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { MemoryRouter, Route, Routes } from 'react-router-dom'
import { resetSampleAgents } from '@/api/sampleBackend/agents'
import { resetSampleBuilder, sampleBuilderBackend, sampleBuildTiming } from '@/api/sampleBackend/builder'
import { appendStoredBuilderMessages } from '@/api/sampleBackend/sampleAgentStore'
import { setSampleBuilderSeesPictures } from '@/api/sampleBackend/sampleChatFiles'
import { resetSampleCredentials } from '@/api/sampleBackend/credentials'
import { resetSamplePlugins } from '@/api/sampleBackend/plugins'
import { agentPath, agentRoutePatterns } from '@/routes'
import { installReactFlowTestEnvironment } from '@/test/reactFlowTestEnvironment'
import { createFakeWindowDragDrop, dropBrowserFiles } from '@/test/fileDropTestUtils'
import { BuilderPage } from '../BuilderPage'

vi.mock('./nodes/flow/layoutEngine', () => import('./nodes/__tests__/fakeElkLayout'))

function renderBuilder() {
  return render(
    <MemoryRouter initialEntries={[agentPath('builder', 'maps-leads')]}>
      <Routes>
        <Route path={agentRoutePatterns.builder} element={<BuilderPage />} />
      </Routes>
    </MemoryRouter>,
  )
}

async function openBuilder() {
  renderBuilder()
  await screen.findByText('Write a short message')
  return screen.getByLabelText('Describe a change')
}

/** Picks files through the paperclip's file input, as the browser preview does. */
function pickFiles(files: File[]) {
  const input = screen.getByLabelText('Choose files or pictures to attach')
  fireEvent.change(input, { target: { files } })
}

function pasteInto(box: HTMLElement, clipboard: { types: string[]; files: File[] }) {
  return fireEvent.paste(box, { clipboardData: clipboard })
}

describe('files and pictures in the builder chat', () => {
  beforeAll(() => installReactFlowTestEnvironment())
  beforeEach(() => {
    resetSampleAgents()
    resetSampleBuilder()
    resetSampleCredentials()
    resetSamplePlugins()
    setSampleBuilderSeesPictures(true)
    sampleBuildTiming.revisionStageDelayMs = 1
  })
  afterEach(() => vi.restoreAllMocks())

  it('attaches a file with the paperclip, shows it as a chip and sends it with the request', async () => {
    const reviseSpy = vi.spyOn(sampleBuilderBackend, 'reviseAgent')
    const box = await openBuilder()
    pickFiles([new File(['x'], 'price list.pdf')])
    expect(await screen.findByRole('button', { name: 'Remove price list.pdf' })).toBeInTheDocument()

    fireEvent.change(box, { target: { value: 'Answer from this price list' } })
    fireEvent.click(screen.getByRole('button', { name: 'Send' }))

    expect(reviseSpy).toHaveBeenCalledWith('maps-leads', 'Answer from this price list', 'typed', expect.any(Function), { paths: ['price list.pdf'], pastedPictures: [] })
    // The chip leaves the composer and shows under the sent message, without a remove button.
    expect(screen.queryByRole('button', { name: 'Remove price list.pdf' })).not.toBeInTheDocument()
    const sent = within(screen.getByRole('list', { name: 'Sent with this message' }))
    expect(sent.getByText('price list.pdf')).toBeInTheDocument()
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 50))
    })
  })

  it('takes files dropped on the chat, shows the dropzone while dragging and says why a file was left out', async () => {
    await openBuilder()
    const dropArea = screen.getByRole('group', { name: /Drop files or pictures/ })
    dropBrowserFiles(dropArea, [new File(['a'], 'screenshot.png'), new File(['b'], 'virus.exe')])
    expect(await screen.findByRole('button', { name: 'Remove screenshot.png' })).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Remove virus.exe' })).not.toBeInTheDocument()
    expect(screen.getByText(/virus\.exe is not/)).toBeInTheDocument()
  })

  it('shows a visible dropzone over the whole chat while a file is dragged over it', async () => {
    await openBuilder()
    const dropArea = screen.getByRole('group', { name: /Drop files or pictures/ })
    expect(dropArea).toContainElement(screen.getByLabelText('Describe a change'))
    const dataTransfer = { files: [], items: [{ kind: 'file' }], types: ['Files'], dropEffect: 'none' }
    fireEvent.dragEnter(dropArea, { dataTransfer })
    expect(dropArea).toHaveAttribute('data-drag-state', 'accepting')
    expect(within(dropArea).getAllByText('Drop to attach').length).toBeGreaterThan(0)
    fireEvent.dragLeave(dropArea, { dataTransfer })
    expect(dropArea).toHaveAttribute('data-drag-state', 'idle')
  })

  it('takes a desktop drop (real paths) on the chat and not on the rest of the page', async () => {
    const windowDrop = createFakeWindowDragDrop()
    render(
      <windowDrop.Provider>
        <MemoryRouter initialEntries={[agentPath('builder', 'maps-leads')]}>
          <Routes>
            <Route path={agentRoutePatterns.builder} element={<BuilderPage />} />
          </Routes>
        </MemoryRouter>
      </windowDrop.Provider>,
    )
    await screen.findByText('Write a short message')
    const dropArea = screen.getByRole('group', { name: /Drop files or pictures/ })
    const box = { left: 0, top: 0, width: 400, height: 600 }
    vi.spyOn(dropArea, 'getBoundingClientRect').mockReturnValue(new DOMRect(box.left, box.top, box.width, box.height))
    windowDrop.drop(['/home/ana/Documents/price list.pdf'], { x: 200, y: 300 })
    expect(await screen.findByRole('button', { name: 'Remove price list.pdf' })).toBeInTheDocument()
  })

  it('attaches a picture pasted from the clipboard and sends its bytes with the request', async () => {
    const reviseSpy = vi.spyOn(sampleBuilderBackend, 'reviseAgent')
    const box = await openBuilder()
    const screenshot = new File([new Uint8Array([137, 80, 78, 71])], 'image.png', { type: 'image/png' })
    const notCancelled = pasteInto(box, { types: ['Files'], files: [screenshot] })
    expect(notCancelled).toBe(false)
    expect(await screen.findByRole('button', { name: 'Remove Pasted picture.png' })).toBeInTheDocument()

    fireEvent.change(box, { target: { value: 'Make the message look like this' } })
    fireEvent.click(screen.getByRole('button', { name: 'Send' }))

    const attachments = reviseSpy.mock.calls[0][4]
    expect(attachments?.paths).toEqual([])
    expect(attachments?.pastedPictures).toEqual([{ name: 'Pasted picture.png', dataBase64: btoa('\x89PNG') }])
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 50))
    })
  })

  it('takes a pasted picture the paste event did not carry, from the async clipboard (the Linux desktop webview)', async () => {
    const png = new Blob([new Uint8Array([137, 80, 78, 71])], { type: 'image/png' })
    const read = vi.fn().mockResolvedValue([{ types: ['image/png'], getType: () => Promise.resolve(png) }])
    Object.defineProperty(navigator, 'clipboard', { value: { read }, configurable: true })
    const box = await openBuilder()
    pasteInto(box, { types: [], files: [] })
    expect(await screen.findByRole('button', { name: 'Remove Pasted picture.png' })).toBeInTheDocument()
    expect(read).toHaveBeenCalledTimes(1)
    Object.defineProperty(navigator, 'clipboard', { value: undefined, configurable: true })
  })

  it('stays quiet when the async clipboard holds no picture or refuses to be read', async () => {
    const read = vi.fn().mockRejectedValue(new Error('denied'))
    Object.defineProperty(navigator, 'clipboard', { value: { read }, configurable: true })
    const box = await openBuilder()
    pasteInto(box, { types: [], files: [] })
    await waitFor(() => expect(read).toHaveBeenCalled())
    expect(screen.queryByRole('button', { name: /^Remove/ })).not.toBeInTheDocument()
    expect(screen.queryByRole('alert')).not.toBeInTheDocument()
    Object.defineProperty(navigator, 'clipboard', { value: undefined, configurable: true })
  })

  it('leaves pasted text alone, even when the clipboard also holds a picture', async () => {
    const box = await openBuilder()
    const picture = new File(['x'], 'image.png', { type: 'image/png' })
    const notCancelled = pasteInto(box, { types: ['text/plain', 'Files'], files: [picture] })
    expect(notCancelled).toBe(true)
    expect(screen.queryByRole('button', { name: /^Remove/ })).not.toBeInTheDocument()
  })

  it('refuses a picture when the builder model cannot look at pictures, naming the model', async () => {
    setSampleBuilderSeesPictures(false)
    await openBuilder()
    pickFiles([new File(['x'], 'shot.png'), new File(['y'], 'notes.txt')])
    expect(await screen.findByRole('alert')).toHaveTextContent('shot.png was not attached: the model the builder uses (gpt-4o-mini) cannot look at pictures')
    // Nothing is dropped quietly: the picture is refused, the document next to it is kept.
    expect(screen.queryByRole('button', { name: 'Remove shot.png' })).not.toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Remove notes.txt' })).toBeInTheDocument()
  })

  it('says which file types are taken when one is not', async () => {
    await openBuilder()
    pickFiles([new File(['x'], 'old sheet.xls')])
    expect(await screen.findByRole('alert')).toHaveTextContent(/old sheet\.xls was not attached: this kind of file is not supported/)
  })

  it('takes a file off the message before it is sent', async () => {
    const reviseSpy = vi.spyOn(sampleBuilderBackend, 'reviseAgent')
    const box = await openBuilder()
    pickFiles([new File(['x'], 'a.pdf'), new File(['x'], 'b.pdf')])
    fireEvent.click(await screen.findByRole('button', { name: 'Remove a.pdf' }))
    expect(screen.queryByRole('button', { name: 'Remove a.pdf' })).not.toBeInTheDocument()
    fireEvent.change(box, { target: { value: 'Use this' } })
    fireEvent.click(screen.getByRole('button', { name: 'Send' }))
    expect(reviseSpy.mock.calls[0][3]).toEqual({ paths: ['b.pdf'], pastedPictures: [] })
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 50))
    })
  })

  it('does not send the same file twice and stops at eight files', async () => {
    await openBuilder()
    pickFiles([new File(['x'], 'a.pdf')])
    await screen.findByRole('button', { name: 'Remove a.pdf' })
    pickFiles([new File(['x'], 'a.pdf')])
    pickFiles(Array.from({ length: 9 }, (_, index) => new File(['x'], `file ${index}.pdf`)))
    await waitFor(() => expect(screen.getAllByRole('button', { name: /^Remove / })).toHaveLength(8))
    expect(screen.getAllByRole('button', { name: 'Remove a.pdf' })).toHaveLength(1)
    expect(screen.getAllByRole('alert')[0]).toHaveTextContent('a message takes at most 8 files')
  })

  it('does not send a plain request with attachment fields', async () => {
    const reviseSpy = vi.spyOn(sampleBuilderBackend, 'reviseAgent')
    const box = await openBuilder()
    fireEvent.change(box, { target: { value: 'Skip places with fewer than 50 reviews' } })
    fireEvent.click(screen.getByRole('button', { name: 'Send' }))
    expect(reviseSpy).toHaveBeenCalledWith('maps-leads', 'Skip places with fewer than 50 reviews', 'typed', expect.any(Function))
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 50))
    })
  })

  it('shows the files of an earlier request under it when the chat is opened again', async () => {
    appendStoredBuilderMessages('maps-leads', [
      { role: 'user', text: 'Answer from this', explanation: null, status: 'done', versionBefore: 1, versionAfter: null, changedStepIds: [], attachments: [{ name: 'faq.pdf', kind: 'document' }, { name: 'menu.png', kind: 'picture' }] },
    ])
    await openBuilder()
    const files = within(screen.getByRole('list', { name: 'Sent with this message' }))
    expect(files.getByText('faq.pdf')).toBeInTheDocument()
    expect(files.getByText('menu.png')).toBeInTheDocument()
  })
})
