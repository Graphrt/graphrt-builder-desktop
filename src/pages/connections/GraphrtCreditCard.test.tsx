import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { MemoryRouter, Route, Routes } from 'react-router-dom'
import { resetSampleAgents } from '@/api/sampleBackend/agents'
import { resetSampleCredentials, sampleCredentialsBackend } from '@/api/sampleBackend/credentials'
import { resetSampleMcpServers } from '@/api/sampleBackend/mcpServers'
import { resetSamplePlugins } from '@/api/sampleBackend/plugins'
import { BackendError } from '@/api/client'
import * as credentialsApi from '@/api/credentials'
import * as graphrtCreditApi from '@/api/graphrtCredit'
import { sampleGraphrtCredit } from '@/api/sampleBackend/graphrtCredit'
import * as paymentPage from '@/components/credit/paymentPage'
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
  // Pasting a token is the advanced way, under its own summary.
  fireEvent.click(within(dialog).getByText('Advanced: use a token instead'))
  fireEvent.change(within(dialog).getByLabelText('Graphrt token'), { target: { value: token } })
  fireEvent.click(within(dialog).getByRole('button', { name: 'Connect' }))
  return dialog
}

async function signIn() {
  fireEvent.click(await screen.findByRole('button', { name: 'Connect Graphrt Credit' }))
  const dialog = screen.getByRole('dialog', { name: 'Connect Graphrt Credit' })
  fireEvent.click(within(dialog).getByRole('button', { name: 'Sign in with Graphrt' }))
  return dialog
}

beforeEach(() => {
  resetSampleCredentials()
  resetSampleAgents()
  resetSamplePlugins()
  resetSampleMcpServers()
  sampleGraphrtCredit.reset()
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

  it('signs in with the Graphrt account instead of a pasted token, and signing out turns credit off', async () => {
    renderModelsTab()
    await signIn()
    expect(await screen.findByText('Balance: Rp 12,500')).toBeInTheDocument()
    expect(screen.queryByRole('dialog', { name: 'Connect Graphrt Credit' })).not.toBeInTheDocument()
    // With the account there is nothing to replace: only Sign out.
    expect(screen.queryByRole('button', { name: 'Replace key Graphrt Credit' })).not.toBeInTheDocument()
    fireEvent.click(await screen.findByRole('button', { name: 'Sign out of Graphrt Credit' }))
    await waitFor(() => expect(screen.getByRole('button', { name: 'Connect Graphrt Credit' })).toBeInTheDocument())
  })

  it('says why a sign in did not work and keeps the form open', async () => {
    sampleGraphrtCredit.failNextSignIn('the sign in did not finish in time')
    renderModelsTab()
    const dialog = await signIn()
    expect(await within(dialog).findByText('Could not sign in: the sign in did not finish in time')).toBeInTheDocument()
    expect(within(dialog).getByRole('button', { name: 'Sign in with Graphrt' })).toBeEnabled()
  })

  it('says plainly when the sign in ended and offers to sign in again', async () => {
    renderModelsTab()
    await signIn()
    await screen.findByText('Balance: Rp 12,500')
    // The router stops accepting the account (the refresh token was revoked).
    vi.spyOn(graphrtCreditApi, 'getGraphrtCreditBalance').mockRejectedValue(new BackendError('credentials', 'Your Graphrt sign in ended.'))
    cleanup()
    renderModelsTab()
    expect(await screen.findByText(/Your Graphrt sign in ended, so your credit cannot be used now/)).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Sign in again' })).toBeInTheDocument()
  })

  it('tops up through the router: the amount goes out, the page opens, and the balance refreshes when the payment arrives', async () => {
    renderModelsTab()
    await connectWith('grt-good-token')
    await screen.findByText('Balance: Rp 12,500')
    fireEvent.click(screen.getByRole('button', { name: 'Top up' }))
    const dialog = await screen.findByRole('dialog', { name: 'Top up your Graphrt credit' })
    // Under the minimum cannot be sent.
    fireEvent.change(within(dialog).getByLabelText('Amount (Rp)'), { target: { value: '20000' } })
    expect(within(dialog).getByRole('button', { name: 'Continue to payment' })).toBeDisabled()
    fireEvent.click(within(dialog).getByRole('button', { name: 'Rp 250,000' }))
    const start = vi.spyOn(graphrtCreditApi, 'startGraphrtTopUp')
    fireEvent.click(within(dialog).getByRole('button', { name: 'Continue to payment' }))
    expect(await within(dialog).findByText(/The payment page is open in your browser/)).toBeInTheDocument()
    expect(start).toHaveBeenCalledWith(250000)
    // Not paid yet, then paid.
    fireEvent.click(within(dialog).getByRole('button', { name: 'Check my balance' }))
    expect(await within(dialog).findByText(/No payment yet/)).toBeInTheDocument()
    sampleGraphrtCredit.payPendingTopUp()
    fireEvent.click(within(dialog).getByRole('button', { name: 'Check my balance' }))
    expect(await within(dialog).findByText('Payment received. Your balance is now Rp 262,500.')).toBeInTheDocument()
    fireEvent.click(within(dialog).getAllByRole('button', { name: 'Close' }).at(-1)!)
    expect(await screen.findByText('Balance: Rp 262,500')).toBeInTheDocument()
  })

  it('in Graphrt Studio the page opens the payment address itself and keeps a link to it', async () => {
    vi.spyOn(paymentPage, 'pageOpensPaymentPage').mockReturnValue(true)
    const open = vi.spyOn(window, 'open').mockReturnValue(null)
    try {
      renderModelsTab()
      await connectWith('grt-good-token')
      await screen.findByText('Balance: Rp 12,500')
      fireEvent.click(screen.getByRole('button', { name: 'Top up' }))
      const dialog = await screen.findByRole('dialog', { name: 'Top up your Graphrt credit' })
      fireEvent.click(within(dialog).getByRole('button', { name: 'Continue to payment' }))
      const link = await within(dialog).findByRole('link', { name: 'Open the payment page again' })
      expect(link).toHaveAttribute('href', 'https://billing.graphrt.example/pay/sample')
      expect(open).toHaveBeenCalledWith('https://billing.graphrt.example/pay/sample', '_blank', 'noopener,noreferrer')
    } finally {
      vi.mocked(paymentPage.pageOpensPaymentPage).mockRestore()
      open.mockRestore()
    }
  })

  it('explains each thing the router cannot do for a top up, in words and never as a raw error', async () => {
    renderModelsTab()
    await connectWith('grt-good-token')
    await screen.findByText('Balance: Rp 12,500')
    const expected = {
      unavailable: 'Top up is not available in the app yet. Nothing was charged.',
      not_owner: 'Only a team owner can top up the team credit.',
      sign_in_needed: 'Your Graphrt sign in ended.',
      account_needed: 'Top up needs a Graphrt account.',
      busy: 'You can try again in 42 seconds.',
      gateway_rejected: 'The payment service could not create this payment.',
      try_again: 'This top up did not start properly.',
      amount_out_of_range: 'That amount is more than one top up can be.',
    } as const
    for (const [status, text] of Object.entries(expected)) {
      sampleGraphrtCredit.setTopUpAnswer(status as keyof typeof expected)
      fireEvent.click(screen.getByRole('button', { name: 'Top up' }))
      const dialog = await screen.findByRole('dialog', { name: 'Top up your Graphrt credit' })
      fireEvent.click(within(dialog).getByRole('button', { name: 'Continue to payment' }))
      expect(await within(dialog).findByRole('alert')).toHaveTextContent(text)
      fireEvent.click(within(dialog).getByRole('button', { name: 'Cancel' }))
    }
  })

  it('shows no Top up button to someone who may not top the wallet up', async () => {
    vi.spyOn(graphrtCreditApi, 'getGraphrtCreditBalance').mockResolvedValue({ credits: 5000, low: false, canTopUp: false, isTeamWallet: true, canUse: true, trialStatus: null })
    renderModelsTab()
    await connectWith('grt-good-token')
    expect(await screen.findByText('Team balance: Rp 5,000')).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Top up' })).not.toBeInTheDocument()
  })
})
