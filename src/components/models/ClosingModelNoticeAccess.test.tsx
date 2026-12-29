import { render, screen } from '@testing-library/react'
import { resetSampleCredentials } from '@/api/sampleBackend/credentials'
import { DefaultModelClosingNotice } from './ClosingModelNotices'

vi.mock('@/hooks/useCanChange', () => ({ useCanChange: () => ({ canChange: false, reason: 'You may only look' }) }))

beforeEach(() => resetSampleCredentials())
afterEach(() => localStorage.removeItem('graphrt.sample.today'))

describe('the default model note for someone who may not change the default', () => {
  it('says the model closes and who can switch it, without a button that would be refused', async () => {
    localStorage.setItem('graphrt.sample.today', '2027-01-13')
    render(<DefaultModelClosingNotice place="connections" />)
    expect(await screen.findByText('OpenAI shuts down gpt-4o-mini on 14 January 2027')).toBeInTheDocument()
    expect(screen.getByText('An owner of your team can switch it in Connections.')).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Switch to gpt-5.4-mini' })).not.toBeInTheDocument()
  })
})
