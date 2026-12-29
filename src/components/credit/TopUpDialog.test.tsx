import { fireEvent, render, screen } from '@testing-library/react'
import { setLocale } from '@/i18n'
import { TopUpDialog } from './TopUpDialog'

afterEach(() => setLocale('en'))

function show() {
  render(<TopUpDialog isTeamWallet={false} onClose={() => undefined} />)
}

describe('Top up dialog', () => {
  it('says before the payment page what arrives, that QRIS is exactly that, and that the others add a fee, with no fee figure', () => {
    setLocale('en')
    show()
    fireEvent.click(screen.getByRole('button', { name: 'Rp 250,000' }))
    expect(screen.getByText('Credit that arrives Rp 250,000. With QRIS you pay exactly Rp 250,000. With virtual account and e-wallet, a fee is added on the payment page.')).toBeInTheDocument()
  })

  it('in Indonesian too, and not for an amount below the smallest top up', () => {
    setLocale('id')
    show()
    fireEvent.click(screen.getByRole('button', { name: 'Rp 50.000' }))
    expect(screen.getByText('Kredit yang masuk Rp 50.000. Dengan QRIS, Anda membayar tepat Rp 50.000. Dengan virtual account dan e-wallet, biaya ditambahkan di halaman pembayaran.')).toBeInTheDocument()
    fireEvent.change(screen.getByRole('spinbutton'), { target: { value: '10000' } })
    expect(screen.queryByText(/Dengan QRIS/)).not.toBeInTheDocument()
  })
})
