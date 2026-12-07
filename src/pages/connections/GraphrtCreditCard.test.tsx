import { fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { MemoryRouter, Route, Routes } from 'react-router-dom'
import { resetSampleAgents } from '@/api/sampleBackend/agents'
import { resetSampleCredentials, sampleCredentialsBackend } from '@/api/sampleBackend/credentials'
import { resetSampleMcpServers } from '@/api/sampleBackend/mcpServers'
import { resetSamplePlugins } from '@/api/sampleBackend/plugins'
import * as credentialsApi from '@/api/credentials'
import { connectionsTabPattern } from '@/routes'
import { ConnectionsTabPage } from '../ConnectionsPage'

function renderModelsTab() {
  return render(
    <MemoryRouter initialEntries={['/connections/models']}>
      <Routes>
        <Route path={connectionsTabPattern} element={<ConnectionsTabPage />} />
      </Routes>
    </MemoryRouter>,
  )
}

async function connectWith(token: string) {
  fireEvent.click(await screen.findByRole('button', { name: 'Connect Graphrt Credit' }))
  const dialog = screen.getByRole('dialog', { name: 'Connect Graphrt Credit' })
  fireEvent.change(within(dialog).getByLabelText('Graphrt token'), { target: { value: token } })
  fireEvent.click(within(dialog).getByRole('button', { name: 'Connect' }))
  return dialog
}

beforeEach(() => {
  resetSampleCredentials()
  resetSampleAgents()
  resetSamplePlugins()
  resetSampleMcpServers()
})
afterEach(() => vi.restoreAllMocks())

describe('Graphrt Credit card', () => {
  it('is the first model card and starts not connected', async () => {
    renderModelsTab()
    const connect = await screen.findByRole('button', { name: 'Connect Graphrt Credit' })
    expect(connect).toBeInTheDocument()
    expect(screen.getByText('Pay as you go with Graphrt credit. No AI key needed.')).toBeInTheDocument()
    expect(screen.queryByText(/running low/)).not.toBeInTheDocument()
  })

  it('connects with a token, shows the balance and offers Top up', async () => {
    renderModelsTab()
    await connectWith('grt-good-token')
    expect(await screen.findByText('Balance: Rp 12,500')).toBeInTheDocument()
    expect(screen.queryByRole('dialog', { name: 'Connect Graphrt Credit' })).not.toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Top up' })).toBeInTheDocument()
    expect(screen.queryByText('Your Graphrt credit is running low')).not.toBeInTheDocument()
    // Credit is one choice among the others: the default is still the person's own key.
    expect(screen.getByRole('button', { name: 'Use Graphrt Credit by default' })).toBeInTheDocument()
  })

  it('warns when the credit runs low and says what to do', async () => {
    renderModelsTab()
    await connectWith('grt-low-token')
    expect(await screen.findByText('Your Graphrt credit is running low')).toBeInTheDocument()
    expect(screen.getByText(/Rp 850 left/)).toBeInTheDocument()
    expect(screen.getByText('Low')).toBeInTheDocument()
  })

  it('says plainly when the credit is used up', async () => {
    renderModelsTab()
    await connectWith('grt-empty-token')
    expect(await screen.findByText(/Your credit is used up/)).toBeInTheDocument()
  })

  it('keeps the form open with the reason when the token is not accepted', async () => {
    renderModelsTab()
    const dialog = await connectWith('grt-wrong-token')
    expect(await within(dialog).findByText('Could not connect: Graphrt Credit did not accept this token')).toBeInTheDocument()
    expect(screen.queryByText(/Balance:/)).not.toBeInTheDocument()
  })

  it('makes credit the default only when the person asks, and removing it keeps the own key', async () => {
    const setDefault = vi.spyOn(credentialsApi, 'setDefaultModel')
    renderModelsTab()
    await connectWith('grt-good-token')
    fireEvent.click(await screen.findByRole('button', { name: 'Use Graphrt Credit by default' }))
    await waitFor(() => expect(setDefault).toHaveBeenCalledWith({ provider: 'graphrt', name: 'graphrt-auto' }))

    fireEvent.click(await screen.findByRole('button', { name: 'Remove key Graphrt Credit' }))
    await waitFor(() => expect(screen.getByRole('button', { name: 'Connect Graphrt Credit' })).toBeInTheDocument())
    const statuses = await sampleCredentialsBackend.listProviderStatuses()
    expect(statuses.find((status) => status.provider === 'openai')?.configured).toBe(true)
  })
})
