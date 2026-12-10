import { fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { resetSampleTeamActivity } from '@/api/sampleBackend/teamActivity'
import { resetStudioSessionForTests } from '@/host/webSession'
import { setHostKindForTests, webHost } from '@/host'
import { RunComments } from './RunComments'

afterEach(() => {
  setHostKindForTests(null)
  resetStudioSessionForTests()
  resetSampleTeamActivity()
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
})

describe('RunComments', () => {
  it('shows the comments of a run and posts a new one', async () => {
    render(<RunComments runId="sample-run" />)
    expect(await screen.findByText('Prices look right to me, go ahead.')).toBeInTheDocument()
    fireEvent.change(screen.getByLabelText('Write a comment for your team'), { target: { value: 'Send it after lunch' } })
    fireEvent.click(screen.getByRole('button', { name: 'Comment' }))
    // The text box shows the text too, so look for it in the list of comments.
    expect(await within(screen.getByRole('list')).findByText('Send it after lunch')).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'Delete' }))
    await waitFor(() => expect(screen.queryByText('Send it after lunch')).not.toBeInTheDocument())
  })

  it('does not offer the comment box to a viewer', async () => {
    setHostKindForTests('web')
    vi.stubGlobal('fetch', vi.fn(async () => new Response(JSON.stringify({ signedIn: true, csrfToken: 't', role: 'viewer', loginUrl: '/l' }))))
    vi.spyOn(webHost, 'invoke').mockResolvedValue({ comments: [] })
    render(<RunComments runId="r1" />)
    expect(await screen.findByText(/You can read the comments/)).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Comment' })).not.toBeInTheDocument()
  })

  it('shows nothing in the desktop app', () => {
    setHostKindForTests('tauri')
    const { container } = render(<RunComments runId="r1" />)
    expect(container).toBeEmptyDOMElement()
  })
})
