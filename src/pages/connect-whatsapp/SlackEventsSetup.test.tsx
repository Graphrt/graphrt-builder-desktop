import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { MemoryRouter } from 'react-router-dom'
import { resetSampleChannels } from '@/api/sampleBackend/channels'
import { setHostKindForTests } from '@/host'
import { listChannelOptions } from './channelOptions'
import { SlackEventsSetup } from './SlackEventsSetup'

afterEach(() => setHostKindForTests(null))

describe('Slack for a published chatbot', () => {
  beforeEach(() => resetSampleChannels())

  it('checks the two values and says they are saved, then forgets them', async () => {
    render(
      <MemoryRouter>
        <SlackEventsSetup agentId="chatbot-1" />
      </MemoryRouter>,
    )
    const save = await screen.findByRole('button', { name: 'Check with Slack and save' })
    expect(save).toBeDisabled()

    await userEvent.type(screen.getByLabelText('Bot User OAuth Token'), 'hello')
    await userEvent.type(screen.getByLabelText('Signing Secret'), '0123456789abcdef0123456789abcdef')
    await userEvent.click(save)
    expect(await screen.findByRole('alert')).toHaveTextContent('it starts with xoxb-')

    await userEvent.clear(screen.getByLabelText('Bot User OAuth Token'))
    await userEvent.type(screen.getByLabelText('Bot User OAuth Token'), 'xo' + 'xb-1234567890-abcdefghijklmnop')
    await userEvent.click(screen.getByRole('button', { name: 'Check with Slack and save' }))
    expect(await screen.findByText('Slack accepted the bot token.')).toBeInTheDocument()
    // Not published yet: the step points to Publish and has no Request URL to show.
    expect(screen.getByText(/turn on “Answer in Slack” and publish/)).toBeInTheDocument()
    expect(screen.queryByText('Request URL')).not.toBeInTheDocument()

    await userEvent.click(screen.getByRole('button', { name: 'Remove the saved values' }))
    expect(await screen.findByRole('button', { name: 'Check with Slack and save' })).toBeInTheDocument()
  })

  it('offers WhatsApp Business, Slack and Teams in Studio and Telegram and a personal WhatsApp on the computer', () => {
    setHostKindForTests('web')
    expect(listChannelOptions().map((option) => option.id)).toEqual(['business', 'slack', 'teams'])
    setHostKindForTests('tauri')
    expect(listChannelOptions().map((option) => option.id)).toEqual(['telegram', 'business', 'personal', 'slack', 'teams'])
  })
})
