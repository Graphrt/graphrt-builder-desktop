import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { MemoryRouter, Route, Routes } from 'react-router-dom'
import { getAppSettings, updateAppSettings } from '@/api/appSettings'
import { resetSampleAppSettings } from '@/api/sampleBackend/appSettings'
import * as updatesApi from '@/api/updates'
import type { AvailableUpdate, DownloadProgress } from '@/api/updates'
import { SettingsPage } from '@/pages/SettingsPage'
import { routePaths } from '@/routes'
import { AppUpdateProvider } from './AppUpdateProvider'
import { calculateDownloadPercent, describeRunningRuns } from './updateContext'

vi.mock('@/api/updates', async (importOriginal) => ({
  UpdateInstalledNotReopenedError: (await importOriginal<typeof import('@/api/updates')>()).UpdateInstalledNotReopenedError,
  isUpdaterAvailable: vi.fn(),
  getCurrentVersion: vi.fn(),
  checkForUpdate: vi.fn(),
  downloadUpdate: vi.fn(),
  installUpdateAndRelaunch: vi.fn(),
  quitApp: vi.fn(),
  countRunningRuns: vi.fn(),
  getUpdateInstallBlocker: vi.fn(),
  notifyAppUpdate: vi.fn(),
  openReleaseNotesLink: vi.fn(),
  subscribeToUpdateCheckTicks: vi.fn(),
}))

const mockedUpdates = vi.mocked(updatesApi)

const newerVersion: AvailableUpdate = {
  version: '0.2.0',
  currentVersion: '0.1.0',
  releaseNotes: '### Added\n- Auto-update',
  publishedAt: '2026-11-19T00:00:00Z',
}

/** Wall clock the provider reads; tests move it forward. */
let fakeNow = Date.UTC(2026, 11, 2, 9, 0, 0)
const readFakeNow = () => fakeNow
/** The backend's tick listener of the last render. */
let sendUpdateTick: () => void = () => {}

function renderApp(initialPath: string) {
  return render(
    <MemoryRouter initialEntries={[initialPath]}>
      <AppUpdateProvider idlePollIntervalMs={20} now={readFakeNow}>
        <Routes>
          <Route path={routePaths.home} element={<p>Home screen</p>} />
          <Route path={routePaths.settings} element={<SettingsPage />} />
        </Routes>
      </AppUpdateProvider>
    </MemoryRouter>,
  )
}

async function openUpdatesSettings() {
  renderApp(routePaths.settings)
  fireEvent.click(screen.getByRole('button', { name: 'Updates' }))
  return screen.findByRole('region', { name: 'Updates' })
}

/** A download that reports half its bytes, then waits until the test finishes it. */
function holdDownloadAtHalf(): () => void {
  let finishDownload: () => void = () => {}
  mockedUpdates.downloadUpdate.mockImplementation((onProgress: (progress: DownloadProgress) => void) => {
    onProgress({ downloadedBytes: 50, totalBytes: 100 })
    return new Promise<void>((resolve) => {
      finishDownload = resolve
    })
  })
  return () => finishDownload()
}

beforeEach(() => {
  resetSampleAppSettings()
  vi.clearAllMocks()
  window.localStorage.removeItem('graphrt.updateToast.dismissedVersion')
  window.localStorage.removeItem('graphrt.updateNotice.notified')
  fakeNow = Date.UTC(2026, 11, 2, 9, 0, 0)
  sendUpdateTick = () => {}
  mockedUpdates.getUpdateInstallBlocker.mockResolvedValue(null)
  mockedUpdates.notifyAppUpdate.mockResolvedValue(true)
  mockedUpdates.openReleaseNotesLink.mockResolvedValue(undefined)
  mockedUpdates.subscribeToUpdateCheckTicks.mockImplementation((onTick: () => void) => {
    sendUpdateTick = onTick
    return Promise.resolve(() => {})
  })
  mockedUpdates.isUpdaterAvailable.mockReturnValue(true)
  mockedUpdates.getCurrentVersion.mockResolvedValue('0.1.0')
  mockedUpdates.checkForUpdate.mockResolvedValue(null)
  mockedUpdates.downloadUpdate.mockResolvedValue(undefined)
  mockedUpdates.installUpdateAndRelaunch.mockResolvedValue(undefined)
  mockedUpdates.quitApp.mockResolvedValue(undefined)
  mockedUpdates.countRunningRuns.mockResolvedValue(0)
})

describe('Settings > Updates', () => {
  it('shows the version and "Up to date", and checks again on request', async () => {
    const updatesRegion = await openUpdatesSettings()
    expect(await within(updatesRegion).findByText('Version 0.1.0')).toBeInTheDocument()
    expect(await within(updatesRegion).findByText('Up to date')).toBeInTheDocument()
    fireEvent.click(within(updatesRegion).getByRole('button', { name: 'Check for updates' }))
    await waitFor(() => expect(mockedUpdates.checkForUpdate).toHaveBeenCalledTimes(2))
  })

  it('announces a new version with its release notes when automatic download is off', async () => {
    await updateAppSettings({ ...(await getAppSettings()), autoDownloadUpdates: false })
    mockedUpdates.checkForUpdate.mockResolvedValue(newerVersion)
    const updatesRegion = await openUpdatesSettings()
    expect(await within(updatesRegion).findByText('Version 0.2.0 is available')).toBeInTheDocument()
    expect(within(updatesRegion).getByText("What's new in 0.2.0")).toBeInTheDocument()
    expect(within(updatesRegion).getByText('Auto-update')).toBeInTheDocument()
    expect(within(updatesRegion).getByRole('heading', { name: 'Added' })).toBeInTheDocument()
    expect(mockedUpdates.downloadUpdate).not.toHaveBeenCalled()
    fireEvent.click(within(updatesRegion).getByRole('button', { name: 'Download version 0.2.0' }))
    expect(await within(updatesRegion).findByRole('button', { name: 'Restart to update' })).toBeInTheDocument()
  })

  it('shows download progress, then "Restart to update" once downloaded', async () => {
    mockedUpdates.checkForUpdate.mockResolvedValue(newerVersion)
    const finishDownload = holdDownloadAtHalf()
    const updatesRegion = await openUpdatesSettings()
    expect(await within(updatesRegion).findByText('Downloading version 0.2.0… 50%')).toBeInTheDocument()
    expect(within(updatesRegion).getByRole('button', { name: 'Check for updates' })).toBeDisabled()
    finishDownload()
    expect(await within(updatesRegion).findByText(/Version 0\.2\.0 is ready/)).toBeInTheDocument()
    fireEvent.click(within(updatesRegion).getByRole('button', { name: 'Restart to update' }))
    await waitFor(() => expect(mockedUpdates.installUpdateAndRelaunch).toHaveBeenCalledTimes(1))
  })

  it('says why a check failed', async () => {
    mockedUpdates.checkForUpdate.mockRejectedValue(new Error('offline'))
    const updatesRegion = await openUpdatesSettings()
    expect(await within(updatesRegion).findByRole('alert')).toHaveTextContent('Could not check for updates: offline')
  })

  it('saves "Automatically download updates" with the other settings', async () => {
    const updatesRegion = await openUpdatesSettings()
    const autoDownloadToggle = await within(updatesRegion).findByRole('checkbox', { name: /Automatically download updates/ })
    expect(autoDownloadToggle).toBeChecked()
    fireEvent.click(autoDownloadToggle)
    await waitFor(async () => expect((await getAppSettings()).autoDownloadUpdates).toBe(false))
  })

  it('points to the desktop app in the browser preview', async () => {
    mockedUpdates.isUpdaterAvailable.mockReturnValue(false)
    const updatesRegion = await openUpdatesSettings()
    expect(within(updatesRegion).getByText('Updates are available in the desktop app')).toBeInTheDocument()
    expect(within(updatesRegion).queryByRole('button', { name: 'Check for updates' })).not.toBeInTheDocument()
    expect(mockedUpdates.checkForUpdate).not.toHaveBeenCalled()
  })
})

describe('Update ready banner', () => {
  beforeEach(() => {
    mockedUpdates.checkForUpdate.mockResolvedValue(newerVersion)
  })

  it('appears once the update is downloaded and restarts when no agent runs', async () => {
    renderApp(routePaths.home)
    const banner = await screen.findByRole('region', { name: 'Update ready' })
    expect(banner).toHaveTextContent('graphrt 0.2.0 is ready')
    fireEvent.click(within(banner).getByRole('button', { name: 'Restart to update' }))
    await waitFor(() => expect(mockedUpdates.installUpdateAndRelaunch).toHaveBeenCalledTimes(1))
  })

  it('hides on "Later"', async () => {
    renderApp(routePaths.home)
    const banner = await screen.findByRole('region', { name: 'Update ready' })
    fireEvent.click(within(banner).getByRole('button', { name: 'Later' }))
    expect(screen.queryByRole('region', { name: 'Update ready' })).not.toBeInTheDocument()
  })

  it('warns while agents run and restarts by itself once they finish', async () => {
    mockedUpdates.countRunningRuns.mockResolvedValue(2)
    renderApp(routePaths.home)
    const banner = await screen.findByRole('region', { name: 'Update ready' })
    fireEvent.click(within(banner).getByRole('button', { name: 'Restart to update' }))
    expect(await within(banner).findByRole('alert')).toHaveTextContent('2 agent runs are in progress. Restarting now stops them.')
    fireEvent.click(within(banner).getByRole('button', { name: 'Restart when idle' }))
    expect(await within(banner).findByText('graphrt restarts when no agent is running')).toBeInTheDocument()
    await new Promise((resolve) => setTimeout(resolve, 60))
    expect(mockedUpdates.installUpdateAndRelaunch).not.toHaveBeenCalled()
    mockedUpdates.countRunningRuns.mockResolvedValue(0)
    await waitFor(() => expect(mockedUpdates.installUpdateAndRelaunch).toHaveBeenCalledTimes(1))
  })

  it('can restart now even while agents run', async () => {
    mockedUpdates.countRunningRuns.mockResolvedValue(1)
    renderApp(routePaths.home)
    const banner = await screen.findByRole('region', { name: 'Update ready' })
    fireEvent.click(within(banner).getByRole('button', { name: 'Restart to update' }))
    expect(await within(banner).findByRole('alert')).toHaveTextContent('1 agent run is in progress. Restarting now stops it.')
    fireEvent.click(within(banner).getByRole('button', { name: 'Restart now' }))
    await waitFor(() => expect(mockedUpdates.installUpdateAndRelaunch).toHaveBeenCalledTimes(1))
  })

  it('shows an install failure and offers the restart again', async () => {
    mockedUpdates.installUpdateAndRelaunch.mockRejectedValue(new Error('disk full'))
    renderApp(routePaths.home)
    const banner = await screen.findByRole('region', { name: 'Update ready' })
    fireEvent.click(within(banner).getByRole('button', { name: 'Restart to update' }))
    expect(await within(banner).findByRole('alert')).toHaveTextContent('Could not install the update: disk full')
    expect(within(banner).getByRole('button', { name: 'Restart to update' })).toBeInTheDocument()
  })

  it('says the update is installed when the new version did not open, and offers no restart', async () => {
    mockedUpdates.installUpdateAndRelaunch.mockRejectedValue(new updatesApi.UpdateInstalledNotReopenedError('the new version ended right after it started'))
    renderApp(routePaths.home)
    const banner = await screen.findByRole('region', { name: 'Update ready' })
    fireEvent.click(within(banner).getByRole('button', { name: 'Restart to update' }))
    expect(await within(banner).findByRole('alert')).toHaveTextContent(
      'The update is installed, but graphrt could not open the new version by itself. Quit graphrt and open it again.',
    )
    expect(within(banner).queryByRole('button', { name: 'Restart to update' })).not.toBeInTheDocument()
    expect(within(banner).queryByText(/Could not install/)).not.toBeInTheDocument()
    // Without a tray icon the window is the only place to quit.
    fireEvent.click(within(banner).getByRole('button', { name: 'Quit graphrt' }))
    await waitFor(() => expect(mockedUpdates.quitApp).toHaveBeenCalledTimes(1))
    fireEvent.click(within(banner).getByRole('button', { name: 'Later' }))
    await waitFor(() => expect(screen.queryByRole('region', { name: 'Update ready' })).not.toBeInTheDocument())
  })

  it('remembers "Later" for that version after the app restarts, and shows a newer version again', async () => {
    const firstApp = renderApp(routePaths.home)
    fireEvent.click(within(await screen.findByRole('region', { name: 'Update ready' })).getByRole('button', { name: 'Later' }))
    firstApp.unmount()
    renderApp(routePaths.home)
    await waitFor(() => expect(mockedUpdates.downloadUpdate).toHaveBeenCalled())
    await new Promise((resolve) => setTimeout(resolve, 30))
    expect(screen.queryByRole('region', { name: 'Update ready' })).not.toBeInTheDocument()
    cleanup()
    mockedUpdates.checkForUpdate.mockResolvedValue({ ...newerVersion, version: '0.3.0' })
    renderApp(routePaths.home)
    expect(await screen.findByRole('region', { name: 'Update ready' })).toHaveTextContent('graphrt 0.3.0 is ready')
  })

  it('announces an available update when automatic download is off, and downloads it on Update', async () => {
    await updateAppSettings({ ...(await getAppSettings()), autoDownloadUpdates: false })
    renderApp(routePaths.home)
    const toast = await screen.findByRole('region', { name: 'Update available' })
    expect(toast).toHaveTextContent('graphrt 0.2.0 is available')
    expect(toast).toHaveTextContent('You have 0.1.0')
    expect(mockedUpdates.downloadUpdate).not.toHaveBeenCalled()
    fireEvent.click(within(toast).getByRole('button', { name: 'Update' }))
    expect(await screen.findByRole('region', { name: 'Update ready' })).toHaveTextContent('graphrt 0.2.0 is ready')
  })

  it('shows download progress in the corner, which can be hidden', async () => {
    holdDownloadAtHalf()
    renderApp(routePaths.home)
    const toast = await screen.findByRole('region', { name: 'Downloading update' })
    expect(toast).toHaveTextContent('Downloading graphrt 0.2.0… 50%')
    expect(within(toast).getByRole('progressbar')).toHaveAttribute('aria-valuenow', '50')
    fireEvent.click(within(toast).getByRole('button', { name: 'Hide' }))
    expect(screen.queryByRole('region', { name: 'Downloading update' })).not.toBeInTheDocument()
  })

  it('stays hidden on Settings, which has its own Updates section', async () => {
    renderApp(routePaths.settings)
    await waitFor(() => expect(mockedUpdates.downloadUpdate).toHaveBeenCalled())
    expect(screen.queryByRole('region', { name: 'Update ready' })).not.toBeInTheDocument()
  })
})

describe('Release notes in Settings > Updates', () => {
  const markdownNotes = [
    '### Added',
    '',
    '- **Import from GitHub**: paste `owner/repo` (#251)',
    '- See [the docs](https://github.com/Graphrt/graphrt-builder-desktop#readme) or [this](javascript:alert)',
    '',
    '<img src=x onerror="window.notesHacked = true"><script>window.notesHacked = true</script>',
  ].join('\n')

  beforeEach(async () => {
    await updateAppSettings({ ...(await getAppSettings()), autoDownloadUpdates: false })
    mockedUpdates.checkForUpdate.mockResolvedValue({ ...newerVersion, releaseNotes: markdownNotes })
  })

  it('renders headings, bold, code and links instead of raw Markdown', async () => {
    const updatesRegion = await openUpdatesSettings()
    await within(updatesRegion).findByText('Version 0.2.0 is available')
    const notes = within(updatesRegion).getByRole('region', { name: "What's new in 0.2.0" })
    expect(within(notes).getByRole('heading', { name: 'Added' })).toBeInTheDocument()
    expect(within(notes).getByText('Import from GitHub').tagName).toBe('STRONG')
    expect(within(notes).getByText('owner/repo').tagName).toBe('CODE')
    expect(within(notes).getAllByRole('listitem')).toHaveLength(2)
    expect(notes.textContent).not.toMatch(/###|\*\*|`/)
    expect(within(notes).getByRole('link', { name: '#251' })).toHaveAttribute('href', 'https://github.com/Graphrt/graphrt-builder-desktop/pull/251')
  })

  it('keeps HTML as text and links only web addresses, opened in the browser', async () => {
    const updatesRegion = await openUpdatesSettings()
    await within(updatesRegion).findByText('Version 0.2.0 is available')
    const notes = within(updatesRegion).getByRole('region', { name: "What's new in 0.2.0" })
    expect(notes.querySelector('img, script')).toBeNull()
    expect(notes).toHaveTextContent('<script>window.notesHacked = true</script>')
    expect((window as unknown as { notesHacked?: boolean }).notesHacked).toBeUndefined()
    expect(within(notes).queryByRole('link', { name: 'this' })).not.toBeInTheDocument()
    expect(notes).toHaveTextContent('See the docs or this')
    fireEvent.click(within(notes).getByRole('link', { name: 'the docs' }))
    expect(mockedUpdates.openReleaseNotesLink).toHaveBeenCalledWith('https://github.com/Graphrt/graphrt-builder-desktop#readme')
  })
})

describe('Background checks and notifications', () => {
  it('checks again when the backend ticks once the interval passed on the wall clock', async () => {
    renderApp(routePaths.home)
    await waitFor(() => expect(mockedUpdates.checkForUpdate).toHaveBeenCalledTimes(1))
    fakeNow += 60 * 60 * 1000
    sendUpdateTick()
    await new Promise((resolve) => setTimeout(resolve, 20))
    expect(mockedUpdates.checkForUpdate).toHaveBeenCalledTimes(1)
    // A night asleep: the first tick after it checks.
    fakeNow += 12 * 60 * 60 * 1000
    sendUpdateTick()
    await waitFor(() => expect(mockedUpdates.checkForUpdate).toHaveBeenCalledTimes(2))
  })

  it('checks when the window comes back after a while, then shows the toast and notifies', async () => {
    renderApp(routePaths.home)
    await waitFor(() => expect(mockedUpdates.checkForUpdate).toHaveBeenCalledTimes(1))
    mockedUpdates.checkForUpdate.mockResolvedValue(newerVersion)
    fireEvent.focus(window)
    await new Promise((resolve) => setTimeout(resolve, 20))
    expect(mockedUpdates.checkForUpdate).toHaveBeenCalledTimes(1)
    fakeNow += 45 * 60 * 1000
    fireEvent.focus(window)
    expect(await screen.findByRole('region', { name: 'Update ready' })).toHaveTextContent('graphrt 0.2.0 is ready')
    // The notice is sent by an effect that can run after the toast is on screen.
    await waitFor(() => expect(mockedUpdates.notifyAppUpdate).toHaveBeenCalledWith('0.2.0', 'ready'))
    expect(mockedUpdates.notifyAppUpdate).toHaveBeenCalledTimes(1)
  })

  it('notifies "available" once when automatic download is off, also across restarts', async () => {
    await updateAppSettings({ ...(await getAppSettings()), autoDownloadUpdates: false })
    mockedUpdates.checkForUpdate.mockResolvedValue(newerVersion)
    const firstApp = renderApp(routePaths.home)
    await screen.findByRole('region', { name: 'Update available' })
    // The notice is sent by an effect that can run after the toast is on screen.
    await waitFor(() => expect(mockedUpdates.notifyAppUpdate).toHaveBeenCalledWith('0.2.0', 'available'))
    expect(mockedUpdates.downloadUpdate).not.toHaveBeenCalled()
    firstApp.unmount()
    renderApp(routePaths.home)
    await screen.findByRole('region', { name: 'Update available' })
    expect(mockedUpdates.notifyAppUpdate).toHaveBeenCalledTimes(1)
  })

  it('keeps a found update on screen when a later background check fails', async () => {
    await updateAppSettings({ ...(await getAppSettings()), autoDownloadUpdates: false })
    mockedUpdates.checkForUpdate.mockResolvedValue(newerVersion)
    renderApp(routePaths.home)
    await screen.findByRole('region', { name: 'Update available' })
    mockedUpdates.checkForUpdate.mockRejectedValue(new Error('offline'))
    fakeNow += 5 * 60 * 60 * 1000
    sendUpdateTick()
    await waitFor(() => expect(mockedUpdates.checkForUpdate).toHaveBeenCalledTimes(2))
    await new Promise((resolve) => setTimeout(resolve, 20))
    expect(screen.getByRole('region', { name: 'Update available' })).toBeInTheDocument()
  })

  it('says to move graphrt to Applications instead of downloading when it runs from the disk image', async () => {
    mockedUpdates.getUpdateInstallBlocker.mockResolvedValue('runningFromDiskImage')
    mockedUpdates.checkForUpdate.mockResolvedValue(newerVersion)
    renderApp(routePaths.home)
    const toast = await screen.findByRole('region', { name: 'Update available' })
    expect(within(toast).getByRole('alert')).toHaveTextContent('Move graphrt to the Applications folder first, open it from there, then update.')
    expect(within(toast).queryByRole('button', { name: 'Update' })).not.toBeInTheDocument()
    expect(mockedUpdates.downloadUpdate).not.toHaveBeenCalled()
  })
})

describe('update helpers', () => {
  it('computes whole download percents and unknown sizes', () => {
    expect(calculateDownloadPercent(50, 200)).toBe(25)
    expect(calculateDownloadPercent(10, null)).toBeNull()
    expect(calculateDownloadPercent(300, 200)).toBe(100)
  })

  it('describes running runs', () => {
    expect(describeRunningRuns(1)).toBe('1 agent run is in progress')
    expect(describeRunningRuns(3)).toBe('3 agent runs are in progress')
    expect(describeRunningRuns(null)).toBe('Agent runs may be in progress')
  })
})
