import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { setHostKindForTests } from '@/host'
import { webHost } from '@/host/web'
import { useSourcePicker, type PickedSources } from '../useSourcePicker'

function Picker({ onPicked, onError }: { onPicked: (picked: PickedSources) => void; onError: (error: unknown) => void }) {
  const { pickerInputs } = useSourcePicker(onPicked, onError, { files: 'Add files', folder: 'Add a folder' })
  return <div>{pickerInputs}</div>
}

function fileAt(name: string, relativePath?: string): File {
  const file = new File(['text'], name, { type: 'text/plain' })
  if (relativePath) Object.defineProperty(file, 'webkitRelativePath', { value: relativePath })
  return file
}

let upload: ReturnType<typeof vi.spyOn>
let uploadFolder: ReturnType<typeof vi.spyOn>

beforeEach(() => {
  setHostKindForTests('web')
  upload = vi.spyOn(webHost.files, 'upload').mockResolvedValue(['/data/studio-files/acc/uploads/u1/handbook.pdf'])
  uploadFolder = vi.spyOn(webHost.files, 'uploadFolder').mockResolvedValue('uploads/b1/Handbook')
})

afterEach(() => {
  vi.restoreAllMocks()
  setHostKindForTests(null)
})

describe('choosing knowledge files in Studio', () => {
  it('uploads one file in pieces and makes it a file source', async () => {
    const onPicked = vi.fn()
    render(<Picker onPicked={onPicked} onError={vi.fn()} />)
    fireEvent.change(screen.getByLabelText('Add files'), { target: { files: [fileAt('handbook.pdf')] } })
    await waitFor(() => expect(onPicked).toHaveBeenCalledWith({ kind: 'file', locations: ['/data/studio-files/acc/uploads/u1/handbook.pdf'] }))
    expect(upload).toHaveBeenCalledWith(expect.any(Array), expect.objectContaining({ resumable: true }))
  })

  it('puts several files in one folder source instead of one source for each', async () => {
    const onPicked = vi.fn()
    render(<Picker onPicked={onPicked} onError={vi.fn()} />)
    fireEvent.change(screen.getByLabelText('Add files'), { target: { files: [fileAt('a.pdf'), fileAt('b.docx')] } })
    await waitFor(() => expect(onPicked).toHaveBeenCalledWith({ kind: 'folder', locations: ['uploads/b1/Handbook'] }))
    const [entries] = uploadFolder.mock.calls[0]
    expect((entries as Array<{ path: string }>).map((entry) => entry.path.split('/').slice(1).join('/'))).toEqual(['a.pdf', 'b.docx'])
    expect((entries as Array<{ path: string }>)[0].path).toMatch(/^Uploaded files \d{4}-\d{2}-\d{2}\//)
  })

  it('uploads the documents of a folder with their paths inside it and leaves the rest', async () => {
    const onPicked = vi.fn()
    render(<Picker onPicked={onPicked} onError={vi.fn()} />)
    const files = [fileAt('leave.pdf', 'Handbook/hr/leave.pdf'), fileAt('notes.md', 'Handbook/notes.md'), fileAt('photo.png', 'Handbook/photo.png'), fileAt('.DS_Store', 'Handbook/.DS_Store')]
    fireEvent.change(screen.getByLabelText('Add a folder'), { target: { files } })
    await waitFor(() => expect(onPicked).toHaveBeenCalledWith({ kind: 'folder', locations: ['uploads/b1/Handbook'] }))
    const [entries] = uploadFolder.mock.calls[0]
    expect((entries as Array<{ path: string }>).map((entry) => entry.path)).toEqual(['Handbook/hr/leave.pdf', 'Handbook/notes.md'])
  })

  it('reports an upload that failed instead of adding a source', async () => {
    upload.mockRejectedValue({ code: 'knowledge_space_full', message: 'The knowledge space is full' })
    const onPicked = vi.fn()
    const onError = vi.fn()
    render(<Picker onPicked={onPicked} onError={onError} />)
    fireEvent.change(screen.getByLabelText('Add files'), { target: { files: [fileAt('handbook.pdf')] } })
    await waitFor(() => expect(onError).toHaveBeenCalled())
    expect(onPicked).not.toHaveBeenCalled()
  })
})
