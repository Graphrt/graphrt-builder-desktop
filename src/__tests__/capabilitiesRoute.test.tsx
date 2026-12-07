import { fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { App } from '@/App'
import { resetSampleAppSettings } from '@/api/sampleBackend/appSettings'
import { LocaleRoot } from '@/i18n/LocaleRoot'
import { setLocale } from '@/i18n/locale'
import { lastCapabilityStorageKey } from '@/lib/capabilities'
import { capabilitiesPath, connectionsTabPath } from '@/routes'

/** A page loads its code on first visit (a lazy chunk): the wait is for that load, however long the suite makes it. */
const slowPageMilliseconds = 5000

function renderApp(path: string) {
  return render(
    <LocaleRoot>
      <MemoryRouter initialEntries={[path]}>
        <App />
      </MemoryRouter>
    </LocaleRoot>,
  )
}

beforeEach(() => {
  resetSampleAppSettings()
  setLocale('en')
  window.localStorage.setItem('graphrt.sample.onboardingTourStatus', 'skipped')
  window.localStorage.removeItem(lastCapabilityStorageKey)
})

describe('Capabilities', () => {
  it('opens Plugins first, and the tab used last after that', async () => {
    const { unmount } = renderApp(capabilitiesPath)
    expect(await screen.findByRole('heading', { level: 1, name: 'Plugins' }, { timeout: slowPageMilliseconds })).toBeInTheDocument()
    unmount()
    window.localStorage.setItem(lastCapabilityStorageKey, 'skills')
    renderApp(capabilitiesPath)
    expect(await screen.findByRole('heading', { level: 1, name: 'Skills' }, { timeout: slowPageMilliseconds })).toBeInTheDocument()
  })

  it('moves between the four pages with the tabs, and each page keeps its own address', async () => {
    renderApp('/plugins')
    await screen.findByRole('heading', { level: 1, name: 'Plugins' }, { timeout: slowPageMilliseconds })
    const tabs = screen.getAllByRole('navigation', { name: 'Capabilities' })[0]
    expect(within(tabs).getAllByRole('link').map((link) => link.textContent)).toEqual(['Plugins', 'Skills', 'Knowledge', 'Connections'])
    expect(within(tabs).getByRole('link', { name: 'Plugins' })).toHaveAttribute('aria-current', 'page')
    fireEvent.click(within(tabs).getByRole('link', { name: 'Knowledge' }))
    expect(await screen.findByRole('heading', { level: 1, name: 'Knowledge' }, { timeout: slowPageMilliseconds })).toBeInTheDocument()
    // The tab is remembered by an effect after the page shows, so wait for it instead of reading it at once.
    await waitFor(() => expect(window.localStorage.getItem(lastCapabilityStorageKey)).toBe('knowledge'))
  })

  it('keeps the old deep links, such as a Connections tab', async () => {
    renderApp(connectionsTabPath('secrets'))
    expect(await screen.findByRole('heading', { level: 1, name: 'Connections' }, { timeout: slowPageMilliseconds })).toBeInTheDocument()
    expect(screen.getByRole('link', { name: 'Capabilities' })).toHaveAttribute('aria-current', 'page')
  })
})
