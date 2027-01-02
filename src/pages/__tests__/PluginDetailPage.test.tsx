import { fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { MemoryRouter, Route, Routes } from 'react-router-dom'
import { BackendError } from '@/api/client'
import { resetSampleAgents } from '@/api/sampleBackend/agents'
import { resetSampleCredentials } from '@/api/sampleBackend/credentials'
import { resetSamplePlugins, samplePluginsBackend, setSampleBrowserRuntimeStatus, setSampleInstalledPlugin } from '@/api/sampleBackend/plugins'
import { samplePluginSeeds } from '@/api/sampleBackend/samplePluginSeeds'
import { agentPath, pluginDetailPath, pluginDetailPattern, routePaths } from '@/routes'
import { PluginDetailPage } from '../PluginDetailPage'

function renderPluginPage(pluginName: string, listSearch?: string) {
  return render(
    <MemoryRouter initialEntries={[{ pathname: pluginDetailPath(pluginName), state: listSearch ? { listSearch } : null }]}>
      <Routes>
        <Route path={pluginDetailPattern} element={<PluginDetailPage />} />
        <Route path={routePaths.plugins} element={<h1>Plugins list</h1>} />
      </Routes>
    </MemoryRouter>,
  )
}

/** The sample catalog's curated display name of `pluginName`. */
function sampleDisplayName(pluginName: string): string {
  const seed = samplePluginSeeds.find((candidate) => candidate.name === pluginName)
  if (!seed) throw new Error(`no sample plugin ${pluginName}`)
  return seed.displayName
}

async function renderLoadedPluginPage(pluginName: string) {
  renderPluginPage(pluginName)
  await screen.findByRole('heading', { level: 1, name: sampleDisplayName(pluginName) })
}

function getSection(name: string) {
  return screen.getByRole('region', { name })
}

describe('PluginDetailPage', () => {
  beforeEach(() => {
    resetSampleCredentials()
    resetSampleAgents()
    resetSamplePlugins()
  })
  afterEach(() => vi.restoreAllMocks())

  it('lists the steps the app fetches on demand for a plugin that is not installed', async () => {
    const listSteps = vi.spyOn(samplePluginsBackend, 'listPluginCatalogSteps').mockResolvedValue([
      { kind: 'whatsapp-api.send_text', title: 'Send WhatsApp text', description: 'From the plugin detail file' },
    ])
    await renderLoadedPluginPage('whatsapp-api')
    const steps = within(getSection('What it adds')).getByRole('list', { name: 'Steps WhatsApp Cloud API adds' })
    await waitFor(() => expect(steps).toHaveTextContent('From the plugin detail file'))
    expect(listSteps).toHaveBeenCalledWith('whatsapp-api')
  })

  it('keeps the catalog steps when fetching them fails', async () => {
    vi.spyOn(samplePluginsBackend, 'listPluginCatalogSteps').mockRejectedValue(new BackendError('internal', 'offline'))
    await renderLoadedPluginPage('whatsapp-api')
    const steps = within(getSection('What it adds')).getByRole('list', { name: 'Steps WhatsApp Cloud API adds' })
    expect(steps).toHaveTextContent('Sends a text message to a phone number')
  })

  it('shows what a plugin adds and asks for before it is installed, then installs it untrusted', async () => {
    await renderLoadedPluginPage('whatsapp-api')
    expect(screen.getByText('Not installed')).toBeInTheDocument()
    expect(screen.getByText(/It starts untrusted, without settings or secrets/)).toBeInTheDocument()
    expect(screen.getByText('Installing a plugin runs its code on this computer. Trust only plugins you know.')).toBeInTheDocument()
    const asksFor = within(getSection('What it asks for')).getByRole('list', { name: 'What WhatsApp Cloud API asks for' })
    expect(asksFor).toHaveTextContent('Connects to the internet')
    expect(asksFor).toHaveTextContent('Receives secret values in plain text')
    expect(asksFor).toHaveTextContent('Reads these settings')
    expect(within(asksFor).getByText('WHATSAPP_ACCESS_TOKEN')).toBeInTheDocument()
    expect(within(asksFor).getByText('WHATSAPP_PHONE_NUMBER_ID')).toBeInTheDocument()
    const steps = within(getSection('What it adds')).getByRole('list', { name: 'Steps WhatsApp Cloud API adds' })
    expect(steps).toHaveTextContent('Send WhatsApp text')
    expect(steps).toHaveTextContent('Sends a text message to a phone number')
    expect(steps).toHaveTextContent('whatsapp-api.send_text')
    expect(screen.queryByRole('region', { name: 'Set up' })).not.toBeInTheDocument()

    fireEvent.click(screen.getByRole('button', { name: 'Install WhatsApp Cloud API' }))
    expect(await screen.findByText('Needs setup')).toBeInTheDocument()
    expect(within(getSection('Set up')).getByRole('checkbox', { name: 'Trust WhatsApp Cloud API' })).not.toBeChecked()
    const setupSteps = within(getSection('Set up')).getByRole('list', { name: 'Setup steps' })
    expect(within(setupSteps).getAllByRole('listitem')).toHaveLength(3)
    expect(setupSteps).toHaveTextContent(/Install \(done\).*Trust it.*Settings/)
    expect(getSection('Set up')).toHaveTextContent('1 of 3 steps done')
    expect(screen.getByRole('button', { name: 'Remove WhatsApp Cloud API' })).toBeInTheDocument()
  })

  it('titles the page with the display name and keeps the technical name as small text', async () => {
    await renderLoadedPluginPage('whatsapp-api')
    expect(screen.getByRole('heading', { level: 1 })).toHaveTextContent('WhatsApp Cloud API')
    expect(screen.getByLabelText('Plugin name')).toHaveTextContent('whatsapp-api')
    expect(screen.getByRole('complementary', { name: 'About WhatsApp Cloud API' })).toBeInTheDocument()
  })

  it('falls back to the humanized name for a plugin without a display name', async () => {
    const catalog = await samplePluginsBackend.listPluginCatalog(false)
    vi.spyOn(samplePluginsBackend, 'listPluginCatalog').mockResolvedValue({
      ...catalog,
      plugins: catalog.plugins.map((entry) => (entry.name === 'whatsapp-api' ? { ...entry, displayName: '' } : entry)),
    })
    renderPluginPage('whatsapp-api')
    expect(await screen.findByRole('heading', { level: 1, name: 'WhatsApp API' })).toBeInTheDocument()
  })

  it('shows the README warning in a box before anything else', async () => {
    await renderLoadedPluginPage('whatsapp-web')
    const warning = screen.getByRole('note', { name: 'Warning about WhatsApp Web' })
    expect(warning).toHaveTextContent('High terms-of-service risk')
    expect(warning).toHaveTextContent('against the WhatsApp Terms of Service')
  })

  it('trusts a plugin next to a clear warning', async () => {
    const setTrustedSpy = vi.spyOn(samplePluginsBackend, 'setPluginTrusted')
    await samplePluginsBackend.installPlugin('telegram-bot')
    await renderLoadedPluginPage('telegram-bot')
    const setUp = getSection('Set up')
    expect(within(setUp).getByText(/Plugins run code on this computer: only trust plugins you know/)).toBeInTheDocument()
    fireEvent.click(within(setUp).getByRole('checkbox', { name: 'Trust Telegram Bot' }))
    expect(await within(getSection('Set up')).findByRole('checkbox', { name: 'Trust Telegram Bot' })).toBeChecked()
    expect(setTrustedSpy).toHaveBeenCalledWith('telegram-bot', true, { network: true, secrets: true, env: ['TELEGRAM_BOT_TOKEN'] })
  })

  it('puts required settings first and folds optional ones away', async () => {
    await samplePluginsBackend.installPlugin('whatsapp-api')
    await renderLoadedPluginPage('whatsapp-api')
    const setUp = getSection('Set up')
    expect(within(setUp).getByLabelText('WHATSAPP_ACCESS_TOKEN')).toBeVisible()
    expect(within(setUp).getByLabelText('WHATSAPP_GRAPH_VERSION')).not.toBeVisible()
    fireEvent.click(within(setUp).getByText('Optional settings (1)'))
    expect(within(setUp).getByLabelText('WHATSAPP_GRAPH_VERSION')).toBeVisible()
  })

  it('saves and clears a setting without ever showing its value', async () => {
    await renderLoadedPluginPage('google-maps-scraper')
    fireEvent.click(within(getSection('Set up')).getByText('Optional settings (1)'))
    const settingForm = within(getSection('Set up')).getByRole('form', { name: 'Google Maps Scraper setting GOOGLE_MAPS_LANGUAGE' })
    expect(within(settingForm).getByText('Not set')).toBeInTheDocument()
    const settingInput = within(settingForm).getByLabelText('GOOGLE_MAPS_LANGUAGE')
    expect(settingInput).toHaveAttribute('type', 'password')
    fireEvent.change(settingInput, { target: { value: '[LANGUAGE]' } })
    fireEvent.click(within(settingForm).getByRole('button', { name: 'Save GOOGLE_MAPS_LANGUAGE' }))
    expect(await within(settingForm).findByText('Saved')).toBeInTheDocument()
    expect(settingInput).toHaveValue('')
    fireEvent.click(within(settingForm).getByRole('button', { name: 'Clear GOOGLE_MAPS_LANGUAGE' }))
    expect(await within(settingForm).findByText('Not set')).toBeInTheDocument()
  })

  it('links whatsapp-web by QR code once trusted and the browser runtime is ready', async () => {
    setSampleBrowserRuntimeStatus('installed')
    await samplePluginsBackend.installPlugin('whatsapp-web')
    await renderLoadedPluginPage('whatsapp-web')
    const setUp = getSection('Set up')
    expect(setUp).toHaveTextContent('Trust the plugin, then link WhatsApp by scanning a QR code')
    expect(within(setUp).queryByRole('button', { name: 'Link WhatsApp (scan QR code)' })).not.toBeInTheDocument()

    fireEvent.click(within(setUp).getByRole('checkbox', { name: 'Trust WhatsApp Web' }))
    const linkPanel = await within(getSection('Set up')).findByRole('region', { name: 'Link WhatsApp' })
    // The panel first says "Checking…", and its button works once the check is done.
    await waitFor(() => expect(within(linkPanel).getByRole('status')).toHaveTextContent('WhatsApp: Not linked'))
    fireEvent.click(within(linkPanel).getByRole('button', { name: 'Link WhatsApp (scan QR code)' }))
    expect(await within(linkPanel).findByText('Linked')).toBeInTheDocument()
  })

  it('installs the browser runtime from the setup of a plugin that needs it', async () => {
    await renderLoadedPluginPage('google-maps-scraper')
    const setUp = getSection('Set up')
    expect(await within(setUp).findByText('Not installed')).toBeInTheDocument()
    fireEvent.click(within(setUp).getByRole('button', { name: 'Install browser runtime' }))
    expect(await within(setUp).findByText('Installed')).toBeInTheDocument()
  })

  it('installs the browser of a plugin that needs one in the same click, and says so before', async () => {
    setSampleBrowserRuntimeStatus('not_installed')
    const downloadBrowser = vi.spyOn(samplePluginsBackend, 'installBrowserRuntime')
    await renderLoadedPluginPage('whatsapp-web')
    expect(screen.getByText(/It also downloads its own browser \(Chromium, about 150 MB\) once/)).toBeInTheDocument()

    fireEvent.click(screen.getByRole('button', { name: 'Install WhatsApp Web' }))

    await waitFor(() => expect(downloadBrowser).toHaveBeenCalledTimes(1))
    expect(await screen.findByRole('button', { name: 'Remove WhatsApp Web' })).toBeInTheDocument()
  })

  it('keeps the plugin installed and says what to do when its browser does not download', async () => {
    setSampleBrowserRuntimeStatus('not_installed')
    vi.spyOn(samplePluginsBackend, 'installBrowserRuntime').mockRejectedValue(new BackendError('internal', 'connection reset'))
    await renderLoadedPluginPage('whatsapp-web')

    fireEvent.click(screen.getByRole('button', { name: 'Install WhatsApp Web' }))

    expect(await screen.findByText(/it is installed, but its browser \(Chromium\) could not be downloaded: .*connection reset/)).toBeInTheDocument()
    expect(await screen.findByRole('button', { name: 'Remove WhatsApp Web' })).toBeInTheDocument()
  })

  it('updates and removes an installed plugin', async () => {
    await renderLoadedPluginPage('google-maps-scraper')
    expect(screen.getByText('Update available')).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'Update Google Maps Scraper' }))
    expect(await screen.findByText('Installed v1.1.0')).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Update Google Maps Scraper' })).not.toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'Remove Google Maps Scraper' }))
    expect(await screen.findByRole('button', { name: 'Install Google Maps Scraper' })).toBeInTheDocument()
    expect(screen.getByText('Not installed')).toBeInTheDocument()
  })

  it('shows the error when an action fails', async () => {
    vi.spyOn(samplePluginsBackend, 'removePlugin').mockRejectedValue(new BackendError('internal', 'The plugin folder is in use'))
    await renderLoadedPluginPage('website-check')
    fireEvent.click(screen.getByRole('button', { name: 'Remove Website Check' }))
    expect(await screen.findByRole('alert')).toHaveTextContent('Could not remove Website Check: The plugin folder is in use')
  })

  it('shows load errors of an installed plugin', async () => {
    const listInstalled = samplePluginsBackend.listInstalledPlugins
    vi.spyOn(samplePluginsBackend, 'listInstalledPlugins').mockImplementation(async () =>
      (await listInstalled()).map((installedPlugin) => (installedPlugin.name === 'website-check' ? { ...installedPlugin, loadError: 'checksum mismatch' } : installedPlugin)),
    )
    await renderLoadedPluginPage('website-check')
    expect(screen.getByText('Failed to load')).toBeInTheDocument()
    expect(screen.getByRole('alert')).toHaveTextContent('Could not load Website Check: checksum mismatch')
  })

  it('lists the agents that use the plugin, linking to their builder', async () => {
    await renderLoadedPluginPage('google-maps-scraper')
    const agents = await within(getSection('Used by agents')).findByRole('list', { name: 'Agents using Google Maps Scraper' })
    const agentLink = within(agents).getByRole('link', { name: 'Maps leads to WhatsApp' })
    expect(agentLink).toHaveAttribute('href', agentPath('builder', 'maps-leads'))
    expect(agents).toHaveTextContent('Search Google Maps')
  })

  it('says when no agent uses the plugin', async () => {
    await renderLoadedPluginPage('stripe')
    expect(await within(getSection('Used by agents')).findByText('No agent uses Stripe yet')).toBeInTheDocument()
  })

  it('opens the README through the backend', async () => {
    const openReadmeSpy = vi.spyOn(samplePluginsBackend, 'openPluginReadme').mockResolvedValue(undefined)
    await renderLoadedPluginPage('stripe')
    fireEvent.click(within(getSection('About')).getByRole('button', { name: 'Read the README' }))
    await waitFor(() => expect(openReadmeSpy).toHaveBeenCalledWith('stripe'))
  })

  it('goes back to the Plugins list with the filters it came from', async () => {
    renderPluginPage('stripe', '?q=pay')
    expect(await screen.findByRole('link', { name: 'All plugins' })).toHaveAttribute('href', `${routePaths.plugins}?q=pay`)
  })

  it('explains a plugin name that does not exist', async () => {
    renderPluginPage('no-such-plugin')
    expect(await screen.findByText(/No plugin named “no-such-plugin”: the catalog does not list it/)).toBeInTheDocument()
    fireEvent.click(screen.getByRole('link', { name: 'All plugins' }))
    expect(await screen.findByRole('heading', { name: 'Plugins list' })).toBeInTheDocument()
  })
})

describe('PluginDetailPage, an update that asks for more', () => {
  beforeEach(() => {
    resetSampleCredentials()
    resetSampleAgents()
    resetSamplePlugins()
    // The installed 1.0.0 only asked for a setting; 1.1.0 also names web sites and a folder.
    setSampleInstalledPlugin('google-maps-scraper', '1.0.0', { network: true, secrets: false, env: ['GOOGLE_MAPS_LANGUAGE'] })
  })
  afterEach(() => vi.restoreAllMocks())

  it('shows what the plugin asks for, the sites and folders included, with a note that these are its own words', async () => {
    await renderLoadedPluginPage('google-maps-scraper')
    const asksFor = within(getSection('What it asks for')).getByRole('list', { name: 'What Google Maps Scraper asks for' })
    expect(asksFor).toHaveTextContent('Connects to these web sites: www.google.com, *.googleusercontent.com')
    expect(asksFor).toHaveTextContent('Reads and changes these folders: reports')
    expect(screen.getByText(/This is what the plugin says it needs/)).toBeInTheDocument()
  })

  it('shows what is new and updates only after the person approves it', async () => {
    const update = vi.spyOn(samplePluginsBackend, 'updatePlugin')
    await renderLoadedPluginPage('google-maps-scraper')
    fireEvent.click(screen.getByRole('button', { name: 'Update Google Maps Scraper' }))
    const dialog = await screen.findByRole('dialog', { name: 'Google Maps Scraper asks for more' })
    expect(within(dialog).getByText('New in this version')).toBeInTheDocument()
    expect(dialog).toHaveTextContent('Connects to these web sites: www.google.com, *.googleusercontent.com')
    expect(dialog).toHaveTextContent('Reads and changes these folders: reports')
    expect(update).not.toHaveBeenCalled()

    fireEvent.click(within(dialog).getByRole('button', { name: 'Approve and update' }))
    await waitFor(() => expect(update).toHaveBeenCalled())
    const approved = update.mock.calls[0]?.[1]
    expect(approved).toMatchObject({ domains: ['www.google.com', '*.googleusercontent.com'], writeFolders: ['reports'] })
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument())
    expect((await samplePluginsBackend.listInstalledPlugins())[0]?.version).toBe('1.1.0')
  })

  it('changes nothing when the person says not now', async () => {
    const update = vi.spyOn(samplePluginsBackend, 'updatePlugin')
    await renderLoadedPluginPage('google-maps-scraper')
    fireEvent.click(screen.getByRole('button', { name: 'Update Google Maps Scraper' }))
    fireEvent.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Not now' }))
    expect(update).not.toHaveBeenCalled()
    expect((await samplePluginsBackend.listInstalledPlugins()).find((plugin) => plugin.name === 'google-maps-scraper')?.version).toBe('1.0.0')
  })

  it('the backend refuses an update that asks for more than was approved', async () => {
    await expect(samplePluginsBackend.updatePlugin('google-maps-scraper', { network: true, secrets: false, env: ['GOOGLE_MAPS_LANGUAGE'] })).rejects.toMatchObject({ code: 'plugin_asks_for_more' })
    await expect(samplePluginsBackend.updatePlugin('google-maps-scraper')).rejects.toMatchObject({ code: 'plugin_asks_for_more' })
  })
})
