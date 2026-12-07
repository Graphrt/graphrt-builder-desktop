import { act, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { MemoryRouter, Route, Routes } from 'react-router-dom'
import { BackendError, toBackendError } from '@/api/client'
import * as graphrtCreditApi from '@/api/graphrtCredit'
import { resetSampleCredentials } from '@/api/sampleBackend/credentials'
import { CreditRefusalHost } from './CreditRefusalDialog'

function renderHost() {
  return render(
    <MemoryRouter initialEntries={['/somewhere']}>
      <CreditRefusalHost />
      <Routes>
        <Route path="/somewhere" element={<p>Somewhere</p>} />
        <Route path="/connections/models" element={<p>Models tab</p>} />
      </Routes>
    </MemoryRouter>,
  )
}

/** What the backend sends when Graphrt Credit refuses a call. */
function refuse(reason: 'insufficient_credit' | 'confirm_required', detail = '') {
  return toBackendError({ code: 'credit_required', message: 'English headline', details: { reason, detail } })
}

beforeEach(() => resetSampleCredentials())
afterEach(() => vi.restoreAllMocks())

describe('Graphrt Credit refusal dialog', () => {
  it('shows nothing until a call is refused', () => {
    renderHost()
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
  })

  it('explains not enough credit in plain words and offers top up or their own key', async () => {
    renderHost()
    let error!: BackendError
    act(() => {
      error = refuse('insufficient_credit', 'insufficient_credit: this step needs about Rp 4.000, your balance is Rp 1.200')
    })
    // The error itself reads in the app's language, without the router's code word.
    expect(error.message).toBe('Your Graphrt credit is not enough for this. Top up, or use your own AI key.')
    const dialog = await screen.findByRole('dialog', { name: 'Your Graphrt credit is not enough' })
    expect(dialog).toHaveTextContent('Nothing was lost')
    expect(dialog).toHaveTextContent('your balance is Rp 1.200')
    expect(screen.getByRole('button', { name: 'Top up' })).toBeInTheDocument()

    // "Use my own AI key" only opens Connections: it switches nothing by itself.
    fireEvent.click(screen.getByRole('button', { name: 'Use my own AI key' }))
    expect(await screen.findByText('Models tab')).toBeInTheDocument()
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
  })

  it('opens the top up page the router named', async () => {
    const openTopUp = vi.spyOn(graphrtCreditApi, 'openGraphrtTopUpPage').mockResolvedValue()
    renderHost()
    act(() => void refuse('insufficient_credit'))
    fireEvent.click(await screen.findByRole('button', { name: 'Top up' }))
    await waitFor(() => expect(openTopUp).toHaveBeenCalledTimes(1))
  })

  it('shows why top up did not open instead of failing silently', async () => {
    vi.spyOn(graphrtCreditApi, 'openGraphrtTopUpPage').mockRejectedValue(new BackendError('invalid_input', 'Graphrt did not give a page to top up from'))
    renderHost()
    act(() => void refuse('insufficient_credit'))
    fireEvent.click(await screen.findByRole('button', { name: 'Top up' }))
    expect(await screen.findByRole('alert')).toHaveTextContent('Graphrt did not give a page to top up from')
  })

  it('asks before an expensive step and confirms only when the person says yes', async () => {
    const confirm = vi.spyOn(graphrtCreditApi, 'confirmGraphrtCreditStep').mockResolvedValue()
    renderHost()
    act(() => void refuse('confirm_required', 'confirm_required: about Rp 9.000 of your Rp 20.000'))
    const dialog = await screen.findByRole('dialog', { name: 'This step will use a lot of credit' })
    expect(dialog).toHaveTextContent('about Rp 9.000 of your Rp 20.000')
    expect(confirm).not.toHaveBeenCalled()

    fireEvent.click(screen.getByRole('button', { name: 'Yes, use the credit' }))
    await waitFor(() => expect(confirm).toHaveBeenCalledTimes(1))
    expect(await screen.findByText('Confirmed. Try the step again now.')).toBeInTheDocument()
  })

  it('cancelling an expensive step confirms nothing', async () => {
    const confirm = vi.spyOn(graphrtCreditApi, 'confirmGraphrtCreditStep').mockResolvedValue()
    renderHost()
    act(() => void refuse('confirm_required'))
    fireEvent.click(await screen.findByRole('button', { name: 'Cancel' }))
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    expect(confirm).not.toHaveBeenCalled()
  })

  it('ignores a credit_required error without a reason this version knows', () => {
    renderHost()
    act(() => void toBackendError({ code: 'credit_required', message: 'Something new', details: { reason: 'brand_new' } }))
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
  })
})
