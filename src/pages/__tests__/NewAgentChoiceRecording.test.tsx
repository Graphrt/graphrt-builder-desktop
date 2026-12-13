import { render, screen, waitFor } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import type { InstalledPlugin } from '@/api/pluginTypes'
import { recordBrowserPath } from '@/routes'
import { NewAgentChoicePage } from '../NewAgentChoicePage'

/** The "Record a browser task" card of New agent: only where the recording plugin is installed. */

let plugin: Partial<InstalledPlugin> | null = null

vi.mock('@/api/browserRecorder', async (importOriginal) => {
  const original = await importOriginal<typeof import('@/api/browserRecorder')>()
  return { ...original, findBrowserRecorderPlugin: async () => plugin as InstalledPlugin | null }
})

function renderChoice() {
  return render(
    <MemoryRouter>
      <NewAgentChoicePage />
    </MemoryRouter>,
  )
}

describe('New agent: Record a browser task', () => {
  it('offers the card once the recording plugin is installed', async () => {
    plugin = { name: 'browser-automation' }
    renderChoice()

    const card = await screen.findByRole('link', { name: /Record a browser task/ })
    expect(card).toHaveAttribute('href', recordBrowserPath)
    expect(card).toHaveTextContent('Do the task once in a browser window')
  })

  it('does not offer it without the plugin', async () => {
    plugin = null
    renderChoice()

    await screen.findByRole('link', { name: /Describe it to AI/ })
    await waitFor(() => expect(screen.queryByRole('link', { name: /Record a browser task/ })).not.toBeInTheDocument())
  })
})
