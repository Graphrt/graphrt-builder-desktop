import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import type { InstalledPlugin } from '@/api/pluginTypes'
import { BackendError } from '@/api/client'
import { samplePluginsBackend } from '@/api/sampleBackend/plugins'
import { PluginToolApprovalsSection } from './PluginToolApprovals'


function installed(toolApprovals: InstalledPlugin['toolApprovals']): InstalledPlugin {
  return {
    name: 'xendit',
    displayName: 'Xendit',
    version: '1.0.0',
    description: '',
    permissions: { network: true, secrets: true, env: [] },
    trusted: true,
    needsBrowser: false,
    needsNodeRuntime: true,
    nodes: [],
    tools: toolApprovals.map((approval) => approval.tool),
    toolApprovals,
    config: [],
    loadError: null,
    warnings: [],
    readmeUrl: null,
    iconUrl: null,
    source: 'official',
    publisher: null,
    repositoryUrl: null,
    localPath: null,
  }
}

describe('PluginToolApprovalsSection', () => {
  afterEach(() => vi.restoreAllMocks())

  it('lists the tools that ask first and lets one run without asking', async () => {
    const setToolChoice = vi.spyOn(samplePluginsBackend, 'setPluginToolRunsWithoutAsking').mockResolvedValue(installed([]))
    const onChanged = vi.fn()
    render(
      <PluginToolApprovalsSection
        installed={installed([
          { tool: 'create_invoice', description: 'Make an invoice', kind: 'pays', runsWithoutAsking: false },
          { tool: 'send_reminder', description: '', kind: 'sends', runsWithoutAsking: true },
        ])}
        onChanged={onChanged}
      />,
    )

    expect(screen.getByRole('heading', { name: 'Asks you first' })).toBeInTheDocument()
    const invoice = screen.getByRole('checkbox', { name: 'Ask before Create invoice' })
    expect(invoice).toBeChecked()
    expect(screen.getByText('Pays')).toBeInTheDocument()
    expect(screen.getByRole('checkbox', { name: 'Ask before Send reminder' })).not.toBeChecked()
    expect(screen.getByText('Runs without asking')).toBeInTheDocument()

    fireEvent.click(invoice)
    await waitFor(() => expect(onChanged).toHaveBeenCalled())
    expect(setToolChoice).toHaveBeenCalledWith('xendit', 'create_invoice', true)
  })

  it('shows why a choice was not saved', async () => {
    vi.spyOn(samplePluginsBackend, 'setPluginToolRunsWithoutAsking').mockRejectedValue(new BackendError('invalid_input', 'plugin xendit has no tool create_invoice that asks first'))
    render(<PluginToolApprovalsSection installed={installed([{ tool: 'create_invoice', description: '', kind: 'pays', runsWithoutAsking: false }])} onChanged={vi.fn()} />)
    fireEvent.click(screen.getByRole('checkbox', { name: 'Ask before Create invoice' }))
    expect(await screen.findByRole('alert')).toHaveTextContent('Could not save')
  })

  it('is hidden for a plugin whose tools only read', () => {
    const { container } = render(<PluginToolApprovalsSection installed={installed([])} onChanged={vi.fn()} />)
    expect(container).toBeEmptyDOMElement()
  })
})
