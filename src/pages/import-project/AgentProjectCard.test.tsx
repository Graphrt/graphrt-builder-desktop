import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import type { AgentProject } from '@/api/projectTypes'
import { AgentProjectCard } from './AgentProjectCard'

const apiMock = vi.hoisted(() => ({ getAgentProject: vi.fn(), reloadAgentProject: vi.fn(), setBuilderWrites: vi.fn() }))
vi.mock('@/api/projects', () => apiMock)

const project: AgentProject = {
  folder: '/home/ana/shop',
  main: 'workflows/shop.yaml',
  readAt: '2026-12-05T10:00:00Z',
  folderExists: true,
  builderMayWrite: false,
}

beforeEach(() => {
  apiMock.getAgentProject.mockReset()
  apiMock.setBuilderWrites.mockReset()
})

describe('AgentProjectCard', () => {
  it('shows nothing for an agent that was not imported', async () => {
    apiMock.getAgentProject.mockResolvedValue(null)
    const { container } = render(<AgentProjectCard agentId="a1" />)
    await waitFor(() => expect(apiMock.getAgentProject).toHaveBeenCalled())
    expect(container).toBeEmptyDOMElement()
  })

  it('keeps the builder out of the folder until the person ticks it', async () => {
    apiMock.getAgentProject.mockResolvedValue(project)
    apiMock.setBuilderWrites.mockResolvedValue({ ...project, builderMayWrite: true })
    render(<AgentProjectCard agentId="a1" />)
    const tick = await screen.findByRole('checkbox', { name: /Let the builder change the files in this folder/ })
    expect(tick).not.toBeChecked()
    expect(screen.getByText(/comments in a rewritten workflow file are not kept/)).toBeInTheDocument()
    fireEvent.click(tick)
    await waitFor(() => expect(apiMock.setBuilderWrites).toHaveBeenCalledWith('a1', true))
    await waitFor(() => expect(screen.getByRole('checkbox')).toBeChecked())
  })

  it('shows a ticked box as ticked and turns it off again', async () => {
    apiMock.getAgentProject.mockResolvedValue({ ...project, builderMayWrite: true })
    apiMock.setBuilderWrites.mockResolvedValue(project)
    render(<AgentProjectCard agentId="a1" />)
    const tick = await screen.findByRole('checkbox')
    expect(tick).toBeChecked()
    fireEvent.click(tick)
    await waitFor(() => expect(apiMock.setBuilderWrites).toHaveBeenCalledWith('a1', false))
  })

  it('says why the tick could not be saved', async () => {
    apiMock.getAgentProject.mockResolvedValue(project)
    apiMock.setBuilderWrites.mockRejectedValue(new Error('this agent was not imported from a folder'))
    render(<AgentProjectCard agentId="a1" />)
    fireEvent.click(await screen.findByRole('checkbox'))
    expect(await screen.findByRole('alert')).toHaveTextContent('not imported')
  })
})
