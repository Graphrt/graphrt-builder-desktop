import { fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { MemoryRouter, Route, Routes } from 'react-router-dom'
import { BackendError } from '@/api/client'
import { installPluginVersion, listPluginVersions } from '@/api/plugins'
import type { InstalledPlugin, PluginPermissions, PluginVersionInfo } from '@/api/pluginTypes'
import { resetSampleAgents } from '@/api/sampleBackend/agents'
import { resetSampleCredentials } from '@/api/sampleBackend/credentials'
import { resetSamplePlugins, samplePluginsBackend, setSampleInstalledPlugin } from '@/api/sampleBackend/plugins'
import { pluginDetailPath, pluginDetailPattern } from '@/routes'
import { PluginDetailPage } from '../PluginDetailPage'

// The browser preview has no marketplace: the versions and their install come from these mocks.
vi.mock('@/api/plugins', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/api/plugins')>()
  return { ...actual, listPluginVersions: vi.fn(), installPluginVersion: vi.fn() }
})

const MAPS = 'google-maps-scraper'
const BETA = '2.0.0-beta.1'
const INSTALLED_PERMISSIONS: PluginPermissions = { network: true, secrets: false, env: ['GOOGLE_MAPS_LANGUAGE'] }
/** What the beta's package asks for: one more setting and a web site the installed version does not use. */
const BETA_PERMISSIONS: PluginPermissions = { network: true, secrets: false, env: ['GOOGLE_MAPS_LANGUAGE', 'GOOGLE_MAPS_REGION'], domains: ['api.maps.example'] }

function version(versionText: string, overrides: Partial<PluginVersionInfo> = {}): PluginVersionInfo {
  return { version: versionText, channel: versionText.includes('-') ? 'beta' : 'stable', yanked: null, latest: false, latestBeta: false, installed: false, ...overrides }
}

/** The catalog with `name` marked as having other versions (the marketplace's flag). */
function withOtherVersions(name: string) {
  const listCatalog = samplePluginsBackend.listPluginCatalog
  vi.spyOn(samplePluginsBackend, 'listPluginCatalog').mockImplementation(async (refresh) => {
    const catalog = await listCatalog(refresh)
    return { ...catalog, plugins: catalog.plugins.map((entry) => (entry.name === name ? { ...entry, otherVersions: true } : entry)) }
  })
}

/**
 * Like the backend: without permissions it only looks and answers with what the package asks for, and it refuses an
 * approval that leaves out part of it.
 */
function packageAsking(requested: PluginPermissions) {
  vi.mocked(installPluginVersion).mockImplementation(async (name, versionText, approved) => {
    const covers = (wanted: string[] | undefined, have: string[] | undefined) => (wanted ?? []).every((item) => (have ?? []).includes(item))
    if (!approved || !covers(requested.env, approved.env) || !covers(requested.domains, approved.domains) || (requested.secrets && !approved.secrets)) {
      throw new BackendError('plugin_asks_for_more', `plugin ${name} ${versionText} asks for more than you approved`, { plugin: name, version: versionText, requested })
    }
    return { name, version: versionText } as InstalledPlugin
  })
}

function renderPluginPage(pluginName: string) {
  return render(
    <MemoryRouter initialEntries={[pluginDetailPath(pluginName)]}>
      <Routes>
        <Route path={pluginDetailPattern} element={<PluginDetailPage />} />
      </Routes>
    </MemoryRouter>,
  )
}

async function versionButton(versionText: string) {
  const versions = await screen.findByRole('region', { name: 'Versions' })
  return within(versions).findByRole('button', { name: `Use v${versionText}` })
}

describe('PluginDetailPage, a version from the Versions list', () => {
  beforeEach(() => {
    resetSampleCredentials()
    resetSampleAgents()
    resetSamplePlugins()
    vi.mocked(installPluginVersion).mockReset()
    vi.mocked(listPluginVersions).mockReset()
  })
  afterEach(() => vi.restoreAllMocks())

  describe('of an installed plugin', () => {
    beforeEach(() => {
      setSampleInstalledPlugin(MAPS, '1.0.0', INSTALLED_PERMISSIONS)
      withOtherVersions(MAPS)
      vi.mocked(listPluginVersions).mockResolvedValue([version(BETA, { latestBeta: true }), version('1.1.0', { latest: true }), version('1.0.0', { installed: true }), version('0.9.0')])
    })

    it('shows what is new and everything the chosen version asks for, and installs it with that list after the yes', async () => {
      packageAsking(BETA_PERMISSIONS)
      renderPluginPage(MAPS)
      fireEvent.click(await versionButton(BETA))

      const dialog = await screen.findByRole('dialog', { name: 'Google Maps Scraper asks for more' })
      expect(dialog).toHaveTextContent(`Google Maps Scraper v${BETA} asks for more than the version you have`)
      const lists = within(dialog).getAllByRole('list')
      expect(within(dialog).getByText('New in this version')).toBeInTheDocument()
      expect(lists[0]).toHaveTextContent('Reads these settings: GOOGLE_MAPS_REGION')
      expect(lists[0]).toHaveTextContent('api.maps.example')
      expect(lists[0]).not.toHaveTextContent('GOOGLE_MAPS_LANGUAGE')
      // The full list too, so "everything it asks for" is true: internet and what the installed version already has.
      expect(within(dialog).getByText('What it asks for')).toBeInTheDocument()
      expect(lists[1]).toHaveTextContent('Connects to the internet')
      expect(lists[1]).toHaveTextContent('GOOGLE_MAPS_LANGUAGE, GOOGLE_MAPS_REGION')
      // The first press only looked: nothing was approved, so nothing could be installed.
      expect(vi.mocked(installPluginVersion).mock.calls).toEqual([[MAPS, BETA, null]])

      fireEvent.click(within(dialog).getByRole('button', { name: 'Approve and install' }))
      await waitFor(() => expect(installPluginVersion).toHaveBeenCalledTimes(2))
      expect(vi.mocked(installPluginVersion).mock.calls[1]).toEqual([MAPS, BETA, BETA_PERMISSIONS])
      await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument())
    })

    it('installs nothing when the person cancels', async () => {
      packageAsking(BETA_PERMISSIONS)
      renderPluginPage(MAPS)
      fireEvent.click(await versionButton(BETA))
      fireEvent.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Not now' }))

      await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument())
      expect(vi.mocked(installPluginVersion).mock.calls).toEqual([[MAPS, BETA, null]])
      expect(screen.queryByRole('alert')).not.toBeInTheDocument()
    })

    it('asks shortly before going back to an older version that asks for nothing new', async () => {
      const older: PluginPermissions = { network: true, secrets: false, env: [] }
      packageAsking(older)
      renderPluginPage(MAPS)
      fireEvent.click(await versionButton('0.9.0'))

      const dialog = await screen.findByRole('dialog', { name: 'Use v0.9.0 instead of v1.0.0?' })
      expect(dialog).toHaveTextContent('It asks for nothing new.')
      expect(within(dialog).queryByText('New in this version')).not.toBeInTheDocument()
      expect(installPluginVersion).toHaveBeenCalledTimes(1)
      fireEvent.click(within(dialog).getByRole('button', { name: 'Use v0.9.0' }))
      await waitFor(() => expect(installPluginVersion).toHaveBeenCalledWith(MAPS, '0.9.0', older))
    })

    it('says plain text secrets are no longer asked for when only those were dropped', async () => {
      setSampleInstalledPlugin(MAPS, '1.0.0', { network: true, secrets: true, env: [] })
      packageAsking({ network: true, secrets: false, env: [] })
      renderPluginPage(MAPS)
      fireEvent.click(await versionButton('0.9.0'))

      const dialog = await screen.findByRole('dialog', { name: 'Use v0.9.0 instead of v1.0.0?' })
      expect(within(dialog).getByText('No longer asked for')).toBeInTheDocument()
      expect(dialog).toHaveTextContent('Receives secret values in plain text')
    })

    it('keeps the message of a version that needs a newer app', async () => {
      vi.mocked(installPluginVersion).mockRejectedValue(new BackendError('needs_newer_app', 'This plugin needs Graphrt Desktop 9.0.0 or newer.', { minVersion: '9.0.0', appVersion: '0.4.13' }))
      renderPluginPage(MAPS)
      fireEvent.click(await versionButton(BETA))

      const versions = screen.getByRole('region', { name: 'Versions' })
      expect(await within(versions).findByRole('alert')).toHaveTextContent('Could not install it. This plugin needs Graphrt Desktop 9.0.0 or newer.')
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })

    it('keeps the question open and busy while it installs, and says in it why the install failed', async () => {
      let finish: (error: Error) => void = () => {}
      vi.mocked(installPluginVersion).mockImplementation(async (name, versionText, approved) => {
        if (!approved) throw new BackendError('plugin_asks_for_more', 'looked', { plugin: name, version: versionText, requested: BETA_PERMISSIONS })
        await new Promise<void>((_resolve, reject) => {
          finish = reject
        })
        return { name, version: versionText } as InstalledPlugin
      })
      renderPluginPage(MAPS)
      fireEvent.click(await versionButton(BETA))
      const dialog = await screen.findByRole('dialog')
      fireEvent.click(within(dialog).getByRole('button', { name: 'Approve and install' }))

      expect(await within(dialog).findByRole('button', { name: 'Installing…' })).toBeDisabled()
      expect(within(dialog).getByRole('button', { name: 'Not now' })).toBeDisabled()
      finish(new BackendError('internal', 'the download stopped'))
      expect(await within(dialog).findByRole('alert')).toHaveTextContent('Could not install it. the download stopped')
      expect(screen.getByRole('dialog')).toBeInTheDocument()
      expect(within(dialog).getByRole('button', { name: 'Approve and install' })).toBeEnabled()
    })
  })

  it('asks for everything a version asks for before a first install, internet and the code that runs here included', async () => {
    withOtherVersions('whatsapp-api')
    vi.mocked(listPluginVersions).mockResolvedValue([version('0.4.0-beta.1', { latestBeta: true }), version('0.3.0', { latest: true })])
    const requested: PluginPermissions = { network: true, secrets: true, env: ['WHATSAPP_ACCESS_TOKEN'], domains: ['graph.facebook.com'] }
    packageAsking(requested)
    renderPluginPage('whatsapp-api')
    fireEvent.click(await versionButton('0.4.0-beta.1'))

    const dialog = await screen.findByRole('dialog', { name: 'Install WhatsApp Cloud API v0.4.0-beta.1?' })
    expect(dialog).toHaveTextContent('Here is everything WhatsApp Cloud API v0.4.0-beta.1 asks for')
    expect(within(dialog).getByText('What it asks for')).toBeInTheDocument()
    expect(dialog).toHaveTextContent('Connects to the internet')
    expect(dialog).toHaveTextContent('WHATSAPP_ACCESS_TOKEN')
    expect(dialog).toHaveTextContent('graph.facebook.com')
    expect(dialog).toHaveTextContent('Installing a plugin runs its code on this computer')
    expect(vi.mocked(installPluginVersion).mock.calls[0]?.[2]).toBeNull()

    fireEvent.click(within(dialog).getByRole('button', { name: 'Approve and install' }))
    await waitFor(() => expect(installPluginVersion).toHaveBeenCalledTimes(2))
    expect(vi.mocked(installPluginVersion).mock.calls[1]).toEqual(['whatsapp-api', '0.4.0-beta.1', requested])
  })

  it('asks before a first install of a version that asks only for internet access', async () => {
    withOtherVersions('whatsapp-api')
    vi.mocked(listPluginVersions).mockResolvedValue([version('0.4.0-beta.1', { latestBeta: true }), version('0.3.0', { latest: true })])
    packageAsking({ network: true, secrets: false, env: [] })
    renderPluginPage('whatsapp-api')
    fireEvent.click(await versionButton('0.4.0-beta.1'))

    const dialog = await screen.findByRole('dialog', { name: 'Install WhatsApp Cloud API v0.4.0-beta.1?' })
    expect(dialog).toHaveTextContent('Connects to the internet')
    expect(installPluginVersion).toHaveBeenCalledTimes(1)
  })
})

describe('PluginDetailPage, a catalog entry that lists less than its package', () => {
  beforeEach(() => {
    resetSampleCredentials()
    resetSampleAgents()
    resetSamplePlugins()
  })
  afterEach(() => vi.restoreAllMocks())

  it('shows everything the package asks for after Install is refused, and installs once the person agrees', async () => {
    // The catalog leaves the settings out; the sample package (like a real one) still asks for them.
    const listCatalog = samplePluginsBackend.listPluginCatalog
    vi.spyOn(samplePluginsBackend, 'listPluginCatalog').mockImplementation(async (refresh) => {
      const catalog = await listCatalog(refresh)
      const understated = (entry: (typeof catalog.plugins)[number]) => ({ ...entry, permissions: { network: true, secrets: true, env: [] } })
      return { ...catalog, plugins: catalog.plugins.map((entry) => (entry.name === 'whatsapp-api' ? understated(entry) : entry)) }
    })
    const install = vi.spyOn(samplePluginsBackend, 'installPlugin')
    renderPluginPage('whatsapp-api')
    fireEvent.click(await screen.findByRole('button', { name: 'Install WhatsApp Cloud API' }))

    const dialog = await screen.findByRole('dialog', { name: 'Install WhatsApp Cloud API v0.3.0?' })
    expect(dialog).toHaveTextContent('asks for more than the catalog listed')
    expect(dialog).toHaveTextContent('Connects to the internet')
    expect(dialog).toHaveTextContent('WHATSAPP_PHONE_NUMBER_ID')
    expect(screen.queryByRole('alert')).not.toBeInTheDocument()
    expect(await samplePluginsBackend.listInstalledPlugins()).not.toContainEqual(expect.objectContaining({ name: 'whatsapp-api' }))

    fireEvent.click(within(dialog).getByRole('button', { name: 'Approve and install' }))
    expect(await screen.findByText('Needs setup')).toBeInTheDocument()
    expect(install.mock.calls[1]?.[1]?.env).toContain('WHATSAPP_PHONE_NUMBER_ID')
  })
})

describe('PluginDetailPage, an update whose package asks for more than its catalog entry', () => {
  beforeEach(() => {
    resetSampleCredentials()
    resetSampleAgents()
    resetSamplePlugins()
    setSampleInstalledPlugin(MAPS, '1.0.0', { network: true, secrets: false, env: ['GOOGLE_MAPS_LANGUAGE'] })
  })
  afterEach(() => vi.restoreAllMocks())

  it('shows the full list next to what is new, and the full list alone when nothing is new against the installed version', async () => {
    const update = vi.spyOn(samplePluginsBackend, 'updatePlugin')
    // First refusal: one more setting than the dialog showed. Second: only what the installed version has.
    update.mockRejectedValueOnce(new BackendError('plugin_asks_for_more', 'more', { plugin: MAPS, version: '1.1.0', requested: { network: true, secrets: false, env: ['GOOGLE_MAPS_LANGUAGE', 'GOOGLE_MAPS_HIDDEN'], domains: ['www.google.com'] } }))
    update.mockRejectedValueOnce(new BackendError('plugin_asks_for_more', 'more', { plugin: MAPS, version: '1.1.0', requested: { network: true, secrets: false, env: ['GOOGLE_MAPS_LANGUAGE'] } }))
    renderPluginPage(MAPS)
    fireEvent.click(await screen.findByRole('button', { name: 'Update Google Maps Scraper' }))
    const catalogQuestion = await screen.findByRole('dialog')
    expect(within(catalogQuestion).getByText('What it asks for')).toBeInTheDocument()
    fireEvent.click(within(catalogQuestion).getByRole('button', { name: 'Approve and update' }))

    const refused = await screen.findByRole('dialog', { name: 'Google Maps Scraper asks for more' })
    await waitFor(() => expect(refused).toHaveTextContent('The package of Google Maps Scraper v1.1.0 asks for more than the catalog listed'))
    const [added, everything] = within(refused).getAllByRole('list')
    expect(added).toHaveTextContent('GOOGLE_MAPS_HIDDEN')
    expect(everything).toHaveTextContent('Connects to the internet')
    expect(everything).toHaveTextContent('GOOGLE_MAPS_LANGUAGE, GOOGLE_MAPS_HIDDEN')

    fireEvent.click(within(refused).getByRole('button', { name: 'Approve and update' }))
    await waitFor(() => expect(update).toHaveBeenCalledTimes(2))
    const again = await screen.findByRole('dialog')
    await waitFor(() => expect(within(again).queryByText('New in this version')).not.toBeInTheDocument())
    expect(within(again).getByText('What it asks for')).toBeInTheDocument()
    expect(again).toHaveTextContent('GOOGLE_MAPS_LANGUAGE')
  })
})
