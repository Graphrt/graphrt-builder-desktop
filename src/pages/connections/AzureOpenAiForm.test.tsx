import { fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { MemoryRouter, Route, Routes } from 'react-router-dom'
import { resetSampleAgents } from '@/api/sampleBackend/agents'
import { resetSampleCredentials, sampleCredentialsBackend } from '@/api/sampleBackend/credentials'
import { resetSampleMcpServers } from '@/api/sampleBackend/mcpServers'
import { resetSamplePlugins } from '@/api/sampleBackend/plugins'
import type { ProviderStatus } from '@/api/types'
import { buildModelOptionGroups, recommendedModelFor } from '@/lib/modelChoices'
import { connectionsTabPattern } from '@/routes'
import { ConnectionsTabPage } from '../ConnectionsPage'
import { describeAzureProblem, parseDeploymentNames } from './AzureOpenAiForm'
import { describeAzureConnection } from './modelConnections'

function renderModelsTab() {
  return render(
    <MemoryRouter initialEntries={['/connections/models']}>
      <Routes>
        <Route path={connectionsTabPattern} element={<ConnectionsTabPage />} />
      </Routes>
    </MemoryRouter>,
  )
}

function getModelsSection() {
  return screen.getByRole('region', { name: 'AI models' })
}

async function openAzureForm() {
  fireEvent.click(await screen.findByRole('button', { name: 'Connect Azure OpenAI' }))
  // The form opens in a popup, not inside the card: its buttons sit in the popup's footer.
  return screen.getByRole('dialog', { name: 'Connect Azure OpenAI' })
}

function fillAzureForm(form: HTMLElement, values: { endpoint?: string; apiKey?: string; deployments?: string }) {
  if (values.endpoint !== undefined) fireEvent.change(within(form).getByLabelText('Endpoint'), { target: { value: values.endpoint } })
  if (values.apiKey !== undefined) fireEvent.change(within(form).getByLabelText(/^API key/), { target: { value: values.apiKey } })
  if (values.deployments !== undefined) fireEvent.change(within(form).getByLabelText(/^Deployments/), { target: { value: values.deployments } })
}

beforeEach(() => {
  resetSampleCredentials()
  resetSampleAgents()
  resetSamplePlugins()
  resetSampleMcpServers()
})
afterEach(() => vi.restoreAllMocks())

describe('Azure OpenAI helpers', () => {
  it('reads deployment names one per line or comma, each once', () => {
    expect(parseDeploymentNames(' gpt-4o-prod \n\no4-mini, gpt-4o-prod ,')).toEqual(['gpt-4o-prod', 'o4-mini'])
    expect(parseDeploymentNames('   ')).toEqual([])
  })

  it('words every problem Azure can report for people, naming the deployment', () => {
    expect(describeAzureProblem({ kind: 'endpoint_unreachable' })).toMatch(/could not be reached/)
    expect(describeAzureProblem({ kind: 'not_azure_open_ai' })).toMatch(/not an Azure OpenAI resource/)
    expect(describeAzureProblem({ kind: 'key_rejected' })).toMatch(/did not accept this key/)
    expect(describeAzureProblem({ kind: 'deployment_not_found', deployment: 'gpt-5' })).toMatch(/no deployment called "gpt-5"/)
    expect(describeAzureProblem({ kind: 'not_a_chat_deployment', deployment: 'embed' })).toMatch(/"embed" exists, but it cannot write answers/)
    expect(describeAzureProblem({ kind: 'not_an_embedding_deployment', deployment: 'gpt-4o' })).toMatch(/"gpt-4o" exists, but it cannot search knowledge/)
    expect(describeAzureProblem({ kind: 'unexpected', status: 500, message: 'Server busy', deployment: null })).toBe(
      'Azure answered with an error (500): Server busy. Try again in a moment.',
    )
    expect(describeAzureProblem({ kind: 'unexpected', status: 400, message: '', deployment: 'o4-mini' })).toBe('"o4-mini": Azure answered with an error (400).')
  })

  it('offers every connected deployment in the model pickers and defaults to the first', () => {
    const azureOpenai = { endpoint: 'https://acme.openai.azure.com', deployments: ['gpt-4o-prod', 'o4-mini'], apiVersion: null }
    const statuses: ProviderStatus[] = [
      { provider: 'openai', configured: true, baseUrl: null, localCli: null },
      { provider: 'azure-openai', configured: true, baseUrl: null, azureOpenai, localCli: null },
    ]
    expect(recommendedModelFor('azure-openai', azureOpenai)).toEqual({ provider: 'azure-openai', name: 'gpt-4o-prod' })
    // Before the model list arrives, the deployments are offered as they are.
    const groups = buildModelOptionGroups({ provider: 'openai', name: 'gpt-4o-mini' }, statuses, null)
    const azure = groups.find((group) => group.provider === 'azure-openai')
    expect(azure?.label).toBe('Azure OpenAI')
    expect(azure?.choices.map((choice) => choice.name)).toEqual(['gpt-4o-prod', 'o4-mini'])
    expect(describeAzureConnection(azureOpenai)).toBe('acme.openai.azure.com · 2 deployments')
  })
})

describe('Azure OpenAI card', () => {
  it('connects with endpoint, key and deployments, then lists them and can be the default', async () => {
    const connectSpy = vi.spyOn(sampleCredentialsBackend, 'connectAzureOpenAi')
    const setDefaultModelSpy = vi.spyOn(sampleCredentialsBackend, 'setDefaultModel')
    renderModelsTab()
    const form = await openAzureForm()
    expect(form).toHaveAttribute('aria-modal', 'true')
    expect(within(form).getByLabelText('Endpoint')).toHaveFocus()
    // API version stays under a closed "Advanced" until opened.
    expect(within(form).getByText('Advanced').closest('details')).not.toHaveAttribute('open')
    const connectButton = within(form).getByRole('button', { name: 'Check and connect' })
    expect(connectButton).toBeDisabled()
    fillAzureForm(form, { endpoint: 'https://Acme.openai.azure.com/', apiKey: ' azure-key ', deployments: 'gpt-4o-prod\no4-mini' })
    fireEvent.click(connectButton)

    expect(await within(getModelsSection()).findByText('acme.openai.azure.com · 2 deployments')).toBeInTheDocument()
    expect(connectSpy).toHaveBeenCalledWith({
      endpoint: 'https://Acme.openai.azure.com/',
      apiKey: 'azure-key',
      deployments: ['gpt-4o-prod', 'o4-mini'],
      apiVersion: null,
      embeddingDeployment: null,
    })
    expect(screen.queryByRole('form', { name: 'Azure OpenAI key' })).not.toBeInTheDocument()
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    // The key is never shown again, anywhere.
    expect(document.body.textContent).not.toContain('azure-key')

    fireEvent.click(screen.getByRole('button', { name: 'Use Azure OpenAI by default' }))
    await waitFor(() => expect(setDefaultModelSpy).toHaveBeenCalledWith({ provider: 'azure-openai', name: 'gpt-4o-prod' }))
  })

  it('keeps the form open and says what Azure refused, in plain words', async () => {
    renderModelsTab()
    const form = await openAzureForm()
    fillAzureForm(form, { endpoint: 'https://acme.openai.azure.com', apiKey: 'wrong-key', deployments: 'gpt-4o-prod' })
    fireEvent.click(within(form).getByRole('button', { name: 'Check and connect' }))
    expect(await within(form).findByRole('alert')).toHaveTextContent('Azure did not accept this key.')

    fillAzureForm(form, { apiKey: 'good-key', deployments: 'gpt-4o-prod\nmissing-one' })
    fireEvent.click(within(form).getByRole('button', { name: 'Check and connect' }))
    await waitFor(() => expect(within(form).getByRole('alert')).toHaveTextContent('There is no deployment called "missing-one" in this resource.'))
    expect(within(form).getByRole('alert')).not.toHaveTextContent('Azure did not accept this key.')
    expect(screen.getByRole('form', { name: 'Azure OpenAI key' })).toBeInTheDocument()
    expect(screen.getByRole('dialog', { name: 'Connect Azure OpenAI' })).toBeInTheDocument()
  })

  it('connects an embedding deployment for knowledge search', async () => {
    const connectSpy = vi.spyOn(sampleCredentialsBackend, 'connectAzureOpenAi')
    renderModelsTab()
    const form = await openAzureForm()
    fillAzureForm(form, { endpoint: 'https://acme.openai.azure.com', apiKey: 'k', deployments: 'gpt-4o-prod' })
    fireEvent.change(within(form).getByLabelText(/^Embedding deployment/), { target: { value: ' text-embedding-3-small ' } })
    fireEvent.click(within(form).getByRole('button', { name: 'Check and connect' }))
    await waitFor(() => expect(connectSpy).toHaveBeenCalledWith(expect.objectContaining({ embeddingDeployment: 'text-embedding-3-small' })))
    const statuses = await sampleCredentialsBackend.listProviderStatuses()
    expect(statuses.find((status) => status.provider === 'azure-openai')?.azureOpenai?.embeddingDeployment).toBe('text-embedding-3-small')
  })

  it('edits the deployments without asking for the key again, and Remove disconnects', async () => {
    await sampleCredentialsBackend.connectAzureOpenAi({ endpoint: 'https://acme.openai.azure.com', apiKey: 'k', deployments: ['gpt-4o-prod'], apiVersion: null })
    const connectSpy = vi.spyOn(sampleCredentialsBackend, 'connectAzureOpenAi')
    renderModelsTab()
    fireEvent.click(await screen.findByRole('button', { name: 'Edit Azure OpenAI' }))
    const form = screen.getByRole('dialog', { name: 'Edit Azure OpenAI' })
    expect(within(form).getByLabelText('Endpoint')).toHaveValue('https://acme.openai.azure.com')
    expect(within(form).getByLabelText(/^API key/)).toHaveValue('')
    expect(within(form).getByLabelText(/^API key/)).toHaveAttribute('placeholder', 'Leave empty to keep the saved key')
    fillAzureForm(form, { deployments: 'gpt-4o-prod\no4-mini' })
    fireEvent.click(within(form).getByRole('button', { name: 'Check and connect' }))
    expect(await within(getModelsSection()).findByText('acme.openai.azure.com · 2 deployments')).toBeInTheDocument()
    expect(connectSpy).toHaveBeenCalledWith(expect.objectContaining({ apiKey: null, deployments: ['gpt-4o-prod', 'o4-mini'] }))

    fireEvent.click(screen.getByRole('button', { name: 'Remove key Azure OpenAI' }))
    expect(await screen.findByRole('button', { name: 'Connect Azure OpenAI' })).toBeInTheDocument()
    const statuses = await sampleCredentialsBackend.listProviderStatuses()
    expect(statuses.find((status) => status.provider === 'azure-openai')).toMatchObject({ configured: false, azureOpenai: null })
  })
})
