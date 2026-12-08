import { useState } from 'react'
import { render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import type { FileRole, FileRoleSuggestion } from '@/api/types'
import { FileDropTarget } from '@/components/fileDrop'
import { centerOf, createFakeWindowDragDrop, placeElement } from '@/test/fileDropTestUtils'
import { AttachedFilesList, AttachFilesButton } from './AttachedFilesView'
import { attachFileDropAccept, fileFieldsOf, maxAttachedFiles, useAttachedFiles } from './attachedFiles'
import { pickOption } from '@/test/selectUtils'

const desktop = vi.hoisted(() => ({ isDesktop: true, pick: vi.fn<(title: string, multiple: boolean) => Promise<string[]>>(), suggest: vi.fn() }))
vi.mock('@/api/fileDrop', async (importOriginal) => ({ ...(await importOriginal<object>()), pickFilePaths: desktop.pick, picksFilesInPage: () => !desktop.isDesktop }))
vi.mock('@/api/builder', () => ({ suggestFileRoles: desktop.suggest }))

const areaBox = { left: 0, top: 0, width: 600, height: 300 }

/** The builder's answer by extension, as the real classifier would for these fixtures. */
function answer(description: string, paths: string[]): FileRoleSuggestion[] {
  return paths.map((path) => {
    const name = path.split('/').pop() ?? path
    const isDocument = /\.(pdf|docx|md|txt)$/.test(name)
    const knowledge = description.includes('answer')
    const role: FileRole | null = isDocument ? (knowledge ? 'knowledge' : null) : knowledge ? 'knowledge' : 'example'
    const allowed: FileRole[] = isDocument ? ['context', 'knowledge'] : ['example', 'knowledge']
    return { path, name, role, reason: role ? 'usual_example' : 'unclear', allowed }
  })
}

let latestBuildFields: ReturnType<typeof fileFieldsOf> = {}

function Harness({ initialDescription = 'Monthly report' }: { initialDescription?: string }) {
  const [description, setDescription] = useState(initialDescription)
  const attached = useAttachedFiles(description)
  latestBuildFields = fileFieldsOf(attached.files)
  return (
    <FileDropTarget accept={attachFileDropAccept} onDrop={(items) => attached.addPaths(items.map((item) => item.path))} acceptingText="Drop to attach" refusingText="Cannot attach" label="Drop files">
      <textarea aria-label="job" value={description} onChange={(event) => setDescription(event.target.value)} />
      <AttachedFilesList attached={attached} />
      <AttachFilesButton attached={attached} />
    </FileDropTarget>
  )
}

function renderHarness(props: { initialDescription?: string } = {}) {
  const fakeWindow = createFakeWindowDragDrop()
  render(
    <fakeWindow.Provider>
      <Harness {...props} />
    </fakeWindow.Provider>,
  )
  placeElement(screen.getByRole('group', { name: 'Drop files' }), areaBox)
  return fakeWindow
}

function roleOf(name: string): HTMLElement {
  return screen.getByRole('combobox', { name: `What is ${name} for?` })
}

describe('attached files', () => {
  beforeEach(() => {
    desktop.isDesktop = true
    desktop.pick.mockReset()
    desktop.suggest.mockReset().mockImplementation(async (description: string, paths: string[]) => answer(description, paths))
  })

  it('shows nothing until a file is attached, then a row per file with the builder’s decision', async () => {
    desktop.pick.mockResolvedValueOnce(['/data/summary.xlsx', '/data/cv.pdf'])
    renderHarness()
    expect(screen.queryByRole('list', { name: 'Attached files' })).not.toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Attach files' }))
    expect(desktop.pick).toHaveBeenCalledWith('Choose files to attach', true)
    await waitFor(() => expect(roleOf('summary.xlsx')).toHaveAttribute('data-value', 'example'))
    expect(roleOf('cv.pdf')).toHaveAttribute('data-value', '')
    expect(screen.getByText(/What should the builder do with cv\.pdf\?/)).toBeInTheDocument()
    expect(latestBuildFields).toEqual({ exampleFiles: ['/data/summary.xlsx'] })
  })

  it('lets the person change a role, keeps it when the description changes, and decides the others again', async () => {
    desktop.pick.mockResolvedValueOnce(['/data/prices.xlsx', '/data/last.pptx'])
    renderHarness()
    await userEvent.click(screen.getByRole('button', { name: 'Attach files' }))
    await waitFor(() => expect(roleOf('prices.xlsx')).toHaveAttribute('data-value', 'example'))
    await pickOption(userEvent.setup(), roleOf('prices.xlsx'), 'knowledge')
    expect(latestBuildFields).toEqual({ exampleFiles: ['/data/last.pptx'], knowledgeFiles: ['/data/prices.xlsx'] })

    await userEvent.clear(screen.getByLabelText('job'))
    await userEvent.type(screen.getByLabelText('job'), 'answer customers')
    await waitFor(() => expect(roleOf('last.pptx')).toHaveAttribute('data-value', 'knowledge'))
    expect(roleOf('prices.xlsx')).toHaveAttribute('data-value', 'knowledge')
  })

  it('asks the person when the builder cannot be reached instead of assuming a role', async () => {
    desktop.suggest.mockRejectedValue(new Error('offline'))
    desktop.pick.mockResolvedValueOnce(['/data/summary.xlsx'])
    renderHarness()
    await userEvent.click(screen.getByRole('button', { name: 'Attach files' }))
    await waitFor(() => expect(roleOf('summary.xlsx')).toBeEnabled())
    expect(roleOf('summary.xlsx')).toHaveAttribute('data-value', '')
    expect(latestBuildFields).toEqual({})
  })

  it('skips repeats, removes a row and stops at the limit with a message', async () => {
    const many = Array.from({ length: maxAttachedFiles + 2 }, (_, index) => `/data/file${index}.csv`)
    desktop.pick.mockResolvedValueOnce(many).mockResolvedValueOnce(['/data/file0.csv'])
    renderHarness()
    await userEvent.click(screen.getByRole('button', { name: 'Attach files' }))
    await waitFor(() => expect(within(screen.getByRole('list', { name: 'Attached files' })).getAllByRole('listitem')).toHaveLength(maxAttachedFiles))
    expect(screen.getByRole('alert')).toHaveTextContent(`Up to ${maxAttachedFiles} files`)
    await userEvent.click(screen.getByRole('button', { name: 'Attach files' }))
    await userEvent.click(screen.getByRole('button', { name: 'Remove file0.csv' }))
    expect(within(screen.getByRole('list', { name: 'Attached files' })).getAllByRole('listitem')).toHaveLength(maxAttachedFiles - 1)
  })

  it('shows the drop state over the whole area while dragging, takes a drop with real paths, and refuses other types', async () => {
    const fakeWindow = renderHarness()
    const area = screen.getByRole('group', { name: 'Drop files' })

    fakeWindow.dragOver(['/data/summary.xlsx', '/data/policy.pdf'], centerOf(areaBox))
    expect(area).toHaveAttribute('data-drag-state', 'accepting')
    expect(screen.getByRole('status')).toHaveTextContent('Drop to attach')

    fakeWindow.emit({ type: 'leave' })
    fakeWindow.dragOver(['/data/setup.exe'], centerOf(areaBox))
    expect(area).toHaveAttribute('data-drag-state', 'refusing')
    expect(screen.getByText('Cannot attach')).toBeInTheDocument()
    expect(screen.getByRole('status')).toHaveTextContent('setup.exe')
    fakeWindow.emit({ type: 'leave' })
    expect(area).toHaveAttribute('data-drag-state', 'idle')

    fakeWindow.drop(['/data/summary.xlsx', '/data/policy.pdf', '/data/setup.exe'], centerOf(areaBox))
    await waitFor(() => expect(roleOf('summary.xlsx')).toHaveAttribute('data-value', 'example'))
    expect(screen.getByRole('button', { name: 'Remove policy.pdf' })).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Remove setup.exe' })).not.toBeInTheDocument()
    expect(area).toHaveAttribute('data-drag-state', 'idle')
  })

  it('ignores a drop outside the area', async () => {
    const fakeWindow = renderHarness()
    fakeWindow.drop(['/data/summary.xlsx'], { x: 900, y: 900 })
    expect(screen.queryByRole('list', { name: 'Attached files' })).not.toBeInTheDocument()
  })
})
