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
import { defaultBedrockModels, describeBedrockProblem } from './BedrockForm'
import { describeBedrockConnection } from './modelConnections'

const haiku = 'us.anthropic.claude-haiku-4-5-20251001-v1:0'

function renderModelsTab() {
  return render(
    <MemoryRouter initialEntries={['/connections/models']}>
      <Routes>
        <Route path={connectionsTabPattern} element={<ConnectionsTabPage />} />
      </Routes>
    </MemoryRouter>,
  )
}

async function openBedrockForm() {
  fireEvent.click(await screen.findByRole('button', { name: 'Connect Amazon Bedrock' }))
  return screen.getByRole('dialog', { name: 'Connect Amazon Bedrock' })
}

function fill(form: HTMLElement, values: { accessKeyId?: string; secret?: string; models?: string }) {
  if (values.accessKeyId !== undefined) fireEvent.change(within(form).getByLabelText('Access key ID'), { target: { value: values.accessKeyId } })
  if (values.secret !== undefined) fireEvent.change(within(form).getByLabelText(/^Secret access key/), { target: { value: values.secret } })
  if (values.models !== undefined) fireEvent.change(within(form).getByLabelText(/^Models/), { target: { value: values.models } })
}

beforeEach(() => {
  resetSampleCredentials()
  resetSampleAgents()
  resetSamplePlugins()
  resetSampleMcpServers()
})
afterEach(() => vi.restoreAllMocks())

describe('Amazon Bedrock helpers', () => {
  it('words every problem Bedrock can report for people, naming the model', () => {
    expect(describeBedrockProblem({ kind: 'unreachable' })).toMatch(/could not be reached/)
    expect(describeBedrockProblem({ kind: 'key_rejected' })).toMatch(/did not accept this access key/)
    expect(describeBedrockProblem({ kind: 'no_model_access', model: 'm1', message: 'denied' })).toMatch(/may not use "m1"/)
    expect(describeBedrockProblem({ kind: 'model_not_found', model: 'm2', message: '' })).toMatch(/does not know "m2"/)
    expect(describeBedrockProblem({ kind: 'unexpected', message: 'busy', model: null })).toBe('Amazon Bedrock answered with an error: busy. Try again in a moment.')
    expect(describeBedrockProblem({ kind: 'unexpected', message: '', model: 'm3' })).toBe('"m3": Amazon Bedrock answered with an error.')
  })

  it('offers every connected model in the pickers (backup models too) and defaults to the first', () => {
    const bedrock = { region: 'us-east-1', accessKeyId: 'AKIAEXAMPLE012345678', models: defaultBedrockModels }
    const statuses: ProviderStatus[] = [
      { provider: 'openai', configured: true, baseUrl: null, localCli: null },
      { provider: 'bedrock', configured: true, baseUrl: null, bedrock, localCli: null },
    ]
    expect(recommendedModelFor('bedrock', null, bedrock)).toEqual({ provider: 'bedrock', name: haiku })
    const group = buildModelOptionGroups({ provider: 'openai', name: 'gpt-4o-mini' }, statuses, null).find((candidate) => candidate.provider === 'bedrock')
    expect(group?.label).toBe('Amazon Bedrock')
    expect(group?.choices.map((choice) => choice.name)).toEqual(defaultBedrockModels)
    expect(describeBedrockConnection(bedrock)).toBe('us-east-1 · 2 models')
  })
})

describe('Amazon Bedrock card', () => {
  it('connects with a region, access key and the Claude models, then can be the default', async () => {
    const connectSpy = vi.spyOn(sampleCredentialsBackend, 'connectBedrock')
    const setDefaultModelSpy = vi.spyOn(sampleCredentialsBackend, 'setDefaultModel')
    renderModelsTab()
    const form = await openBedrockForm()
    const connectButton = within(form).getByRole('button', { name: 'Check and connect' })
    expect(connectButton).toBeDisabled()
    fill(form, { accessKeyId: ' AKIAEXAMPLE012345678 ', secret: ' aws-secret ' })
    fireEvent.click(connectButton)

    expect(await screen.findByText('us-east-1 · 2 models')).toBeInTheDocument()
    expect(connectSpy).toHaveBeenCalledWith({
      region: 'us-east-1',
      accessKeyId: 'AKIAEXAMPLE012345678',
      secretAccessKey: 'aws-secret',
      models: defaultBedrockModels,
    })
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    expect(document.body.textContent).not.toContain('aws-secret')
    fireEvent.click(screen.getByRole('button', { name: 'Use Amazon Bedrock by default' }))
    await waitFor(() => expect(setDefaultModelSpy).toHaveBeenCalledWith({ provider: 'bedrock', name: haiku }))
  })

  it('keeps the form open and says what Bedrock refused, in plain words', async () => {
    renderModelsTab()
    const form = await openBedrockForm()
    fill(form, { accessKeyId: 'AKIAEXAMPLE012345678', secret: 'wrong-secret' })
    fireEvent.click(within(form).getByRole('button', { name: 'Check and connect' }))
    expect(await within(form).findByRole('alert')).toHaveTextContent('AWS did not accept this access key.')

    fill(form, { secret: 'good', models: `${haiku}\nanthropic.denied-model` })
    fireEvent.click(within(form).getByRole('button', { name: 'Check and connect' }))
    await waitFor(() => expect(within(form).getByRole('alert')).toHaveTextContent('may not use "anthropic.denied-model"'))
    expect(screen.getByRole('form', { name: 'Amazon Bedrock key' })).toBeInTheDocument()
  })
})
