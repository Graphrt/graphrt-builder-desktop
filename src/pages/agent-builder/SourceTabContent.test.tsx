import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import type { ProjectFile } from '@/api/projectTypes'
import { fileLabel, SourceTabContent } from './SourceTabContent'

const apiMock = vi.hoisted(() => ({ listAgentFiles: vi.fn(), readAgentFile: vi.fn() }))
vi.mock('@/api/projects', () => apiMock)

const files: ProjectFile[] = [
  { path: 'workflows/report.yaml', kind: 'workflow', bytes: 900 },
  { path: 'metrics/by_country.sql', kind: 'sql', bytes: 300 },
  { path: 'rules/write-system.md', kind: 'rules', bytes: 400 },
  { path: 'graphrt.yaml', kind: 'project', bytes: 80 },
]
const texts: Record<string, string> = {
  'workflows/report.yaml': 'name: report',
  'metrics/by_country.sql': 'SELECT country FROM raw',
  'rules/write-system.md': 'Write short sentences.',
  'graphrt.yaml': 'run: {}',
}

beforeEach(() => {
  apiMock.listAgentFiles.mockReset()
  apiMock.readAgentFile.mockReset()
  apiMock.readAgentFile.mockImplementation(async (_agent: string, path: string) => texts[path])
})

describe('SourceTabContent', () => {
  it('shows the stored document for an agent that is one document', async () => {
    apiMock.listAgentFiles.mockResolvedValue([])
    render(<SourceTabContent agentId="a1" agentVersion={1} flowYaml={'name: greeter\ngraph: {}'} />)
    expect(await screen.findByText(/name: greeter/)).toBeInTheDocument()
    expect(screen.queryByRole('navigation')).not.toBeInTheDocument()
    expect(apiMock.readAgentFile).not.toHaveBeenCalled()
  })

  it('lists the files by group and shows the workflow first', async () => {
    apiMock.listAgentFiles.mockResolvedValue(files)
    render(<SourceTabContent agentId="a1" agentVersion={1} flowYaml="name: x" />)
    const list = await screen.findByRole('navigation', { name: 'Files of this agent' })
    expect(list).toHaveTextContent('Workflow')
    expect(list).toHaveTextContent('SQL')
    expect(list).toHaveTextContent('Instructions')
    expect(screen.getByRole('button', { name: 'report.yaml' })).toHaveAttribute('aria-current', 'true')
    expect(await screen.findByText('name: report')).toBeInTheDocument()
    expect(screen.getByText(/Read only/)).toBeInTheDocument()
  })

  it('shows the file that is chosen, and nothing can be edited', async () => {
    apiMock.listAgentFiles.mockResolvedValue(files)
    render(<SourceTabContent agentId="a1" agentVersion={1} flowYaml="name: x" />)
    fireEvent.click(await screen.findByRole('button', { name: 'by_country.sql' }))
    expect(await screen.findByText('SELECT country FROM raw')).toBeInTheDocument()
    expect(apiMock.readAgentFile).toHaveBeenLastCalledWith('a1', 'metrics/by_country.sql')
    expect(screen.queryByRole('textbox')).not.toBeInTheDocument()
  })

  it('says why a file cannot be read instead of showing nothing', async () => {
    apiMock.listAgentFiles.mockResolvedValue(files)
    apiMock.readAgentFile.mockRejectedValue(new Error('this agent has no such file'))
    render(<SourceTabContent agentId="a1" agentVersion={1} flowYaml="name: x" />)
    expect(await screen.findByText(/no such file/)).toBeInTheDocument()
  })

  it('falls back to the document when the files cannot be listed', async () => {
    apiMock.listAgentFiles.mockRejectedValue(new Error('offline'))
    render(<SourceTabContent agentId="a1" agentVersion={1} flowYaml="name: kept" />)
    expect(await screen.findByText(/name: kept/)).toBeInTheDocument()
  })

  it('lists the files again when a new version is saved', async () => {
    apiMock.listAgentFiles.mockResolvedValue(files)
    const { rerender } = render(<SourceTabContent agentId="a1" agentVersion={1} flowYaml="name: x" />)
    await screen.findByRole('navigation')
    rerender(<SourceTabContent agentId="a1" agentVersion={2} flowYaml="name: x" />)
    await waitFor(() => expect(apiMock.listAgentFiles).toHaveBeenCalledTimes(2))
  })
})

describe('fileLabel', () => {
  it('drops the folder a file is grouped under', () => {
    expect(fileLabel('metrics/by_country.sql')).toBe('by_country.sql')
    expect(fileLabel('graphrt.yaml')).toBe('graphrt.yaml')
  })
})
