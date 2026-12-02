import { useState } from 'react'
import { render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { centerOf, createFakeWindowDragDrop, placeElement } from '@/test/fileDropTestUtils'
import { ExampleFilesPicker, maxExampleFiles } from './ExampleFilesPicker'

const desktop = vi.hoisted(() => ({ isDesktop: true, pick: vi.fn<(title: string, multiple: boolean) => Promise<string[]>>() }))
vi.mock('@/api/client', async (importOriginal) => ({ ...(await importOriginal<object>()), isDesktopApp: () => desktop.isDesktop }))
vi.mock('@/api/fileDrop', async (importOriginal) => ({ ...(await importOriginal<object>()), pickFilePaths: desktop.pick }))

const zoneBox = { left: 0, top: 0, width: 400, height: 120 }

function Harness({ initial = [] as string[], onChange = (_paths: string[]) => {} }) {
  const [paths, setPaths] = useState(initial)
  return (
    <ExampleFilesPicker
      paths={paths}
      onChange={(next) => {
        setPaths(next)
        onChange(next)
      }}
    />
  )
}

function renderPicker(props: { initial?: string[]; onChange?: (paths: string[]) => void } = {}) {
  const fakeWindow = createFakeWindowDragDrop()
  render(
    <fakeWindow.Provider>
      <Harness {...props} />
    </fakeWindow.Provider>,
  )
  return fakeWindow
}

function chips(): string[] {
  return within(screen.getByRole('list', { name: 'Example files' }))
    .getAllByRole('listitem')
    .map((item) => item.textContent ?? '')
}

describe('ExampleFilesPicker', () => {
  beforeEach(() => {
    desktop.isDesktop = true
    desktop.pick.mockReset()
  })

  it('starts as a small link and opens a drop zone with the one-line help', async () => {
    renderPicker()
    expect(screen.queryByRole('group')).not.toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Add example files' }))
    const zone = screen.getByRole('group', { name: 'Drop example files (Excel, CSV, Parquet, PowerPoint)' })
    expect(zone).toHaveAccessibleDescription('graphrt reads only the sheet names, column names and template marks, never the values')
  })

  it('adds picked files as chips, skips repeats, and removes a chip', async () => {
    desktop.pick.mockResolvedValueOnce(['/data/summary.xlsx', '/data/transactions.csv']).mockResolvedValueOnce(['/data/transactions.csv', '/data/last.pptx'])
    const onChange = vi.fn()
    renderPicker({ onChange })
    await userEvent.click(screen.getByRole('button', { name: 'Add example files' }))

    await userEvent.click(screen.getByRole('button', { name: 'Choose files…' }))
    await waitFor(() => expect(chips()).toEqual(['summary.xlsx', 'transactions.csv']))
    expect(desktop.pick).toHaveBeenCalledWith('Choose example files', true)
    await userEvent.click(screen.getByRole('button', { name: 'Choose files…' }))
    await waitFor(() => expect(chips()).toEqual(['summary.xlsx', 'transactions.csv', 'last.pptx']))

    await userEvent.click(screen.getByRole('button', { name: 'Remove transactions.csv' }))
    expect(chips()).toEqual(['summary.xlsx', 'last.pptx'])
    expect(onChange).toHaveBeenLastCalledWith(['/data/summary.xlsx', '/data/last.pptx'])
  })

  it('takes dropped data files and refuses other kinds', async () => {
    const fakeWindow = renderPicker()
    await userEvent.click(screen.getByRole('button', { name: 'Add example files' }))
    const zone = screen.getByRole('group', { name: /Drop example files/ })
    placeElement(zone, zoneBox)

    fakeWindow.drop(['/data/notes.pdf'], centerOf(zoneBox))
    expect(screen.queryByRole('list', { name: 'Example files' })).not.toBeInTheDocument()

    fakeWindow.drop(['/data/sales.parquet', '/data/daily.tsv'], centerOf(zoneBox))
    await waitFor(() => expect(chips()).toEqual(['sales.parquet', 'daily.tsv']))
  })

  it('keeps at most the files one build takes and says so', async () => {
    desktop.pick.mockResolvedValueOnce(Array.from({ length: maxExampleFiles + 2 }, (_, index) => `/data/file${index}.csv`))
    renderPicker()
    await userEvent.click(screen.getByRole('button', { name: 'Add example files' }))
    await userEvent.click(screen.getByRole('button', { name: 'Choose files…' }))
    await waitFor(() => expect(chips()).toHaveLength(maxExampleFiles))
    expect(screen.getByRole('alert')).toHaveTextContent(`Up to ${maxExampleFiles} example files`)
  })

  it('opens already showing the chosen files', () => {
    renderPicker({ initial: ['/data/summary.xlsx'] })
    expect(chips()).toEqual(['summary.xlsx'])
  })

  it('says when the picker cannot open', async () => {
    desktop.pick.mockRejectedValueOnce(new Error('no dialog'))
    renderPicker()
    await userEvent.click(screen.getByRole('button', { name: 'Add example files' }))
    await userEvent.click(screen.getByRole('button', { name: 'Choose files…' }))
    expect(await screen.findByRole('alert')).toHaveTextContent('Could not open the file picker: no dialog')
  })
})
