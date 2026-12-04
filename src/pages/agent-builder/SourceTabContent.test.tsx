import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import type { ProjectFile } from '@/api/projectTypes'
import { fileLabel, SourceTabContent } from './SourceTabContent'

const apiMock = vi.hoisted(() => ({
  listAgentFiles: vi.fn(),
  readAgentFile: vi.fn(),
  saveProjectFile: vi.fn(),
  exportAgentProject: vi.fn(),
}))
vi.mock('@/api/projects', () => apiMock)
const access = vi.hoisted(() => ({ canChange: true }))
vi.mock('@/hooks/useCanChange', () => ({
  useCanChange: () => ({ canChange: access.canChange, reason: access.canChange ? null : 'View only' }),
}))

const files: ProjectFile[] = [
  { path: 'workflows/report.yaml', kind: 'workflow', bytes: 900, hash: 'h1', editable: false },
  { path: 'metrics/by_country.sql', kind: 'sql', bytes: 300, hash: 'h2', editable: true },
  { path: 'rules/write-system.md', kind: 'rules', bytes: 400, hash: 'h3', editable: true },
  { path: 'graphrt.yaml', kind: 'project', bytes: 80, hash: 'h4', editable: false },
]
const texts: Record<string, string> = {
  'workflows/report.yaml': 'name: report',
  'metrics/by_country.sql': 'SELECT country FROM raw',
  'rules/write-system.md': 'Write short sentences.',
  'graphrt.yaml': 'run: {}',
}

beforeEach(() => {
  access.canChange = true
  apiMock.listAgentFiles.mockReset()
  apiMock.readAgentFile.mockReset()
  apiMock.saveProjectFile.mockReset()
  apiMock.exportAgentProject.mockReset()
  apiMock.readAgentFile.mockImplementation(async (_agent: string, path: string) => texts[path])
})

describe('SourceTabContent', () => {
  it('shows the stored document for an agent that is one document', async () => {
    apiMock.listAgentFiles.mockResolvedValue([])
    render(<SourceTabContent agentId="a1" agentName="Report" agentVersion={1} flowYaml={'name: greeter\ngraph: {}'} />)
    expect(await screen.findByText(/name: greeter/)).toBeInTheDocument()
    expect(screen.queryByRole('navigation')).not.toBeInTheDocument()
    expect(apiMock.readAgentFile).not.toHaveBeenCalled()
  })

  it('lists the files by group and shows the workflow first', async () => {
    apiMock.listAgentFiles.mockResolvedValue(files)
    render(<SourceTabContent agentId="a1" agentName="Report" agentVersion={1} flowYaml="name: x" />)
    const list = await screen.findByRole('navigation', { name: 'Files of this agent' })
    expect(list).toHaveTextContent('Workflow')
    expect(list).toHaveTextContent('SQL')
    expect(list).toHaveTextContent('Instructions')
    expect(screen.getByRole('button', { name: 'report.yaml' })).toHaveAttribute('aria-current', 'true')
    expect(await screen.findByText('name: report')).toBeInTheDocument()
    expect(screen.getByText(/edit it here or ask the builder/)).toBeInTheDocument()
  })

  it('shows the file that is chosen, and nothing can be edited', async () => {
    apiMock.listAgentFiles.mockResolvedValue(files)
    render(<SourceTabContent agentId="a1" agentName="Report" agentVersion={1} flowYaml="name: x" />)
    fireEvent.click(await screen.findByRole('button', { name: 'by_country.sql' }))
    expect(await screen.findByText('SELECT country FROM raw')).toBeInTheDocument()
    expect(apiMock.readAgentFile).toHaveBeenLastCalledWith('a1', 'metrics/by_country.sql')
    expect(screen.queryByRole('textbox')).not.toBeInTheDocument()
  })

  it('says why a file cannot be read instead of showing nothing', async () => {
    apiMock.listAgentFiles.mockResolvedValue(files)
    apiMock.readAgentFile.mockRejectedValue(new Error('this agent has no such file'))
    render(<SourceTabContent agentId="a1" agentName="Report" agentVersion={1} flowYaml="name: x" />)
    expect(await screen.findByText(/no such file/)).toBeInTheDocument()
  })

  it('falls back to the document when the files cannot be listed', async () => {
    apiMock.listAgentFiles.mockRejectedValue(new Error('offline'))
    render(<SourceTabContent agentId="a1" agentName="Report" agentVersion={1} flowYaml="name: kept" />)
    expect(await screen.findByText(/name: kept/)).toBeInTheDocument()
  })

  it('lists the files again when a new version is saved', async () => {
    apiMock.listAgentFiles.mockResolvedValue(files)
    const { rerender } = render(<SourceTabContent agentId="a1" agentName="Report" agentVersion={1} flowYaml="name: x" />)
    await screen.findByRole('navigation')
    rerender(<SourceTabContent agentId="a1" agentName="Report" agentVersion={2} flowYaml="name: x" />)
    await waitFor(() => expect(apiMock.listAgentFiles).toHaveBeenCalledTimes(2))
  })
})

describe('editing and exporting', () => {
  it('saves an edited SQL file as a new version with the hash and version it started from', async () => {
    apiMock.listAgentFiles.mockResolvedValue(files)
    apiMock.saveProjectFile.mockResolvedValue({ agent: {}, note: null })
    const onSaved = vi.fn()
    render(<SourceTabContent agentId="a1" agentName="Report" agentVersion={3} flowYaml="name: x" onSaved={onSaved} />)
    fireEvent.click(await screen.findByRole('button', { name: 'by_country.sql' }))
    await screen.findByText('SELECT country FROM raw')
    fireEvent.click(screen.getByRole('button', { name: 'Edit' }))
    const box = screen.getByRole('textbox', { name: 'Text of metrics/by_country.sql' })
    expect(box).toHaveValue('SELECT country FROM raw')
    expect(screen.getByRole('button', { name: 'Save as a new version' })).toBeDisabled()
    fireEvent.change(box, { target: { value: 'SELECT country, gmv FROM raw' } })
    fireEvent.click(screen.getByRole('button', { name: 'Save as a new version' }))
    await waitFor(() =>
      expect(apiMock.saveProjectFile).toHaveBeenCalledWith('a1', 'metrics/by_country.sql', 'SELECT country, gmv FROM raw', 'h2', 3),
    )
    await waitFor(() => expect(onSaved).toHaveBeenCalled())
    expect(screen.queryByRole('textbox')).not.toBeInTheDocument()
  })

  it('keeps the text and says why when a save is refused, and cancel drops it', async () => {
    apiMock.listAgentFiles.mockResolvedValue(files)
    apiMock.saveProjectFile.mockRejectedValue(new Error('this file changed since you opened it'))
    render(<SourceTabContent agentId="a1" agentName="Report" agentVersion={1} flowYaml="name: x" />)
    fireEvent.click(await screen.findByRole('button', { name: 'write-system.md' }))
    await screen.findByText('Write short sentences.')
    fireEvent.click(screen.getByRole('button', { name: 'Edit' }))
    fireEvent.change(screen.getByRole('textbox'), { target: { value: 'Write long sentences.' } })
    fireEvent.click(screen.getByRole('button', { name: 'Save as a new version' }))
    expect(await screen.findByRole('alert')).toHaveTextContent('changed since you opened it')
    expect(screen.getByRole('textbox')).toHaveValue('Write long sentences.')
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }))
    expect(screen.queryByRole('textbox')).not.toBeInTheDocument()
  })

  it('offers no edit for the workflow and project files', async () => {
    apiMock.listAgentFiles.mockResolvedValue(files)
    render(<SourceTabContent agentId="a1" agentName="Report" agentVersion={1} flowYaml="name: x" />)
    await screen.findByText('name: report')
    expect(screen.queryByRole('button', { name: 'Edit' })).not.toBeInTheDocument()
  })

  it('exports the project with the warning in view', async () => {
    apiMock.listAgentFiles.mockResolvedValue(files)
    apiMock.exportAgentProject.mockResolvedValue('/home/ana/Downloads/report.zip')
    render(<SourceTabContent agentId="a1" agentName="Report" agentVersion={1} flowYaml="name: x" />)
    await screen.findByRole('navigation')
    expect(screen.getByText('The SQL may name your clients. No example data is included.')).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'Export project (zip)' }))
    await waitFor(() => expect(apiMock.exportAgentProject).toHaveBeenCalledWith('a1', 'Report', 'Save the project'))
    expect(await screen.findByRole('status')).toHaveTextContent('Saved to /home/ana/Downloads/report.zip')
  })

  it('leaves editing and export to people who may change the agent', async () => {
    access.canChange = false
    apiMock.listAgentFiles.mockResolvedValue(files)
    render(<SourceTabContent agentId="a1" agentName="Report" agentVersion={1} flowYaml="name: x" />)
    fireEvent.click(await screen.findByRole('button', { name: 'by_country.sql' }))
    await screen.findByText('SELECT country FROM raw')
    expect(screen.queryByRole('button', { name: 'Edit' })).not.toBeInTheDocument()
    expect(screen.queryByRole('button', { name: /Export project/ })).not.toBeInTheDocument()
  })
})

describe('fileLabel', () => {
  it('drops the folder a file is grouped under', () => {
    expect(fileLabel('metrics/by_country.sql')).toBe('by_country.sql')
    expect(fileLabel('graphrt.yaml')).toBe('graphrt.yaml')
  })
})
