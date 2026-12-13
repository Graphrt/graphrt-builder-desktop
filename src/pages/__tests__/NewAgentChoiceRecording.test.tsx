import { render, screen, waitFor } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import type { InstalledPlugin } from '@/api/pluginTypes'
import { recordBrowserPath } from '@/routes'
import { NewAgentChoicePage } from '../NewAgentChoicePage'

/** The "Record a browser task" card of New agent: in the desktop app only; without the plugin it says it installs it. */

let plugin: Partial<InstalledPlugin> | null = null
let desktop = true

vi.mock('@/api/browserRecorder', async (importOriginal) => {
  const original = await importOriginal<typeof import('@/api/browserRecorder')>()
  return { ...original, canRecordBrowser: () => desktop, findBrowserRecorderPlugin: async () => plugin as InstalledPlugin | null }
})

function renderChoice() {
  return render(
    <MemoryRouter>
      <NewAgentChoicePage />
    </MemoryRouter>,
  )
}

describe('New agent: Record a browser task', () => {
  beforeEach(() => {
    desktop = true
  })

  it('offers the card once the recording plugin is installed', async () => {
    plugin = { name: 'browser-automation' }
    renderChoice()

    const card = await screen.findByRole('link', { name: /Record a browser task/ })
    expect(card).toHaveAttribute('href', recordBrowserPath)
    expect(card).toHaveTextContent('Do the task once in a browser window')
    await waitFor(() => expect(card).toHaveTextContent('Start recording'))
  })

  it('offers the same card without the plugin, saying it installs it', async () => {
    plugin = null
    renderChoice()

    const card = await screen.findByRole('link', { name: /Record a browser task/ })
    expect(card).toHaveAttribute('href', recordBrowserPath)
    expect(card).toHaveTextContent('Install and record')
  })

  it('does not offer it where no window can open', async () => {
    desktop = false
    renderChoice()

    await screen.findByRole('link', { name: /Describe it to AI/ })
    expect(screen.queryByRole('link', { name: /Record a browser task/ })).not.toBeInTheDocument()
  })
})
