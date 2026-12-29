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

/** Like the backend: refuses an approval that leaves out part of what the package asks for, with everything it asks for. */
function packageAsking(requested: PluginPermissions) {
  vi.mocked(installPluginVersion).mockImplementation(async (name, versionText, approved) => {
    const covers = (wanted: string[] | undefined, have: string[] | undefined) => (wanted ?? []).every((item) => (have ?? []).includes(item))
    if (!covers(requested.env, approved.env) || !covers(requested.domains, approved.domains)) {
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

    it('shows what is new in the chosen version and installs it with everything its package asks for after the yes', async () => {
      packageAsking(BETA_PERMISSIONS)
      renderPluginPage(MAPS)
      fireEvent.click(await versionButton(BETA))

      const dialog = await screen.findByRole('dialog', { name: 'Google Maps Scraper asks for more' })
      expect(dialog).toHaveTextContent(`Google Maps Scraper v${BETA} asks for more than the version you have`)
      expect(within(dialog).getByText('New in this version')).toBeInTheDocument()
      expect(dialog).toHaveTextContent('Reads these settings: GOOGLE_MAPS_REGION')
      expect(dialog).toHaveTextContent('api.maps.example')
      expect(dialog).not.toHaveTextContent('GOOGLE_MAPS_LANGUAGE')
      // The only call so far was the check with what the installed version already has, which the backend refused.
      expect(vi.mocked(installPluginVersion).mock.calls).toEqual([[MAPS, BETA, INSTALLED_PERMISSIONS]])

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
      expect(installPluginVersion).toHaveBeenCalledTimes(1)
      expect(screen.queryByRole('alert')).not.toBeInTheDocument()
    })

    it('goes back to an older version that asks for less without a question', async () => {
      packageAsking({ network: true, secrets: false, env: [] })
      renderPluginPage(MAPS)
      fireEvent.click(await versionButton('0.9.0'))

      await waitFor(() => expect(installPluginVersion).toHaveBeenCalledWith(MAPS, '0.9.0', INSTALLED_PERMISSIONS))
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
      expect(installPluginVersion).toHaveBeenCalledTimes(1)
    })

    it('keeps the message of a version that needs a newer app', async () => {
      vi.mocked(installPluginVersion).mockRejectedValue(new BackendError('needs_newer_app', 'This plugin needs Graphrt Desktop 9.0.0 or newer.', { minVersion: '9.0.0', appVersion: '0.4.13' }))
      renderPluginPage(MAPS)
      fireEvent.click(await versionButton(BETA))

      const versions = screen.getByRole('region', { name: 'Versions' })
      expect(await within(versions).findByRole('alert')).toHaveTextContent('Could not install it. This plugin needs Graphrt Desktop 9.0.0 or newer.')
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
  })

  it('asks for everything a version asks for before a first install', async () => {
    withOtherVersions('whatsapp-api')
    vi.mocked(listPluginVersions).mockResolvedValue([version('0.4.0-beta.1', { latestBeta: true }), version('0.3.0', { latest: true })])
    const requested: PluginPermissions = { network: true, secrets: true, env: ['WHATSAPP_ACCESS_TOKEN'], domains: ['graph.facebook.com'] }
    packageAsking(requested)
    renderPluginPage('whatsapp-api')
    fireEvent.click(await versionButton('0.4.0-beta.1'))

    const dialog = await screen.findByRole('dialog', { name: 'WhatsApp Cloud API asks for more' })
    expect(dialog).toHaveTextContent('Here is everything WhatsApp Cloud API v0.4.0-beta.1 asks for')
    expect(within(dialog).getByText('What it asks for')).toBeInTheDocument()
    expect(dialog).toHaveTextContent('WHATSAPP_ACCESS_TOKEN')
    expect(dialog).toHaveTextContent('graph.facebook.com')
    expect(vi.mocked(installPluginVersion).mock.calls[0]?.[2]).toEqual({ network: false, secrets: false, env: [] })

    fireEvent.click(within(dialog).getByRole('button', { name: 'Approve and install' }))
    await waitFor(() => expect(installPluginVersion).toHaveBeenCalledTimes(2))
    expect(vi.mocked(installPluginVersion).mock.calls[1]).toEqual(['whatsapp-api', '0.4.0-beta.1', requested])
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

    const dialog = await screen.findByRole('dialog', { name: 'WhatsApp Cloud API asks for more' })
    expect(dialog).toHaveTextContent('asks for more than the catalog listed')
    expect(dialog).toHaveTextContent('WHATSAPP_PHONE_NUMBER_ID')
    expect(screen.queryByRole('alert')).not.toBeInTheDocument()
    expect(await samplePluginsBackend.listInstalledPlugins()).not.toContainEqual(expect.objectContaining({ name: 'whatsapp-api' }))

    fireEvent.click(within(dialog).getByRole('button', { name: 'Approve and install' }))
    expect(await screen.findByText('Needs setup')).toBeInTheDocument()
    expect(install.mock.calls[1]?.[1]?.env).toContain('WHATSAPP_PHONE_NUMBER_ID')
  })
})
