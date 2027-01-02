import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { MemoryRouter, Route, Routes, useParams } from 'react-router-dom'
import { BackendError } from '@/api/client'
import { resetSamplePlugins, samplePluginsBackend, setSampleBrowserRuntimeStatus } from '@/api/sampleBackend/plugins'
import { agentPath, agentRoutePatterns, routePaths } from '@/routes'
import { ConnectWhatsAppPage } from '../ConnectWhatsAppPage'

/** Lets the plugin and browser runtime loads settle (tests that assert right away). */
async function settleLoads() {
  await act(async () => {})
}

function renderConnectWhatsAppPage() {
  return render(
    <MemoryRouter initialEntries={[routePaths.connectWhatsApp]}>
      <Routes>
        <Route path={agentRoutePatterns.connectWhatsApp} element={<ConnectWhatsAppPage />} />
        <Route path={agentRoutePatterns.builder} element={<p>Builder screen</p>} />
      </Routes>
    </MemoryRouter>,
  )
}

async function installAndTrust(pluginLabel: string) {
  fireEvent.click(await screen.findByRole('button', { name: `Install ${pluginLabel}` }))
  fireEvent.click(await screen.findByRole('checkbox', { name: `Trust ${pluginLabel}` }))
  expect(await screen.findByRole('checkbox', { name: `Trust ${pluginLabel}` })).toBeChecked()
}

async function saveSetting(label: RegExp, value: string, variable: string) {
  fireEvent.change(await screen.findByLabelText(label), { target: { value } })
  const form = screen.getByRole('form', { name: `WhatsApp Cloud API setting ${variable}` })
  fireEvent.click(within(form).getByRole('button', { name: /^Save / }))
  expect(await within(screen.getByRole('form', { name: `WhatsApp Cloud API setting ${variable}` })).findByText('Saved')).toBeInTheDocument()
}

describe('ConnectWhatsAppPage', () => {
  beforeEach(() => resetSamplePlugins())
  afterEach(() => vi.restoreAllMocks())

  it('offers the official API and a personal number, and focuses Close', async () => {
    renderConnectWhatsAppPage()
    await settleLoads()
    expect(screen.getByRole('dialog', { name: 'Connect a channel' })).toBeInTheDocument()
    expect(screen.getByRole('radio', { name: /Telegram/ })).not.toBeChecked()
    expect(screen.getByRole('radio', { name: /WhatsApp Business \(official API\)/ })).not.toBeChecked()
    expect(screen.getByRole('radio', { name: /Personal WhatsApp \(QR\)/ })).not.toBeChecked()
    expect(screen.queryByRole('img', { name: 'QR code to link WhatsApp' })).not.toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Close' })).toHaveFocus()
  })

  it('returns to the builder on Close', async () => {
    renderConnectWhatsAppPage()
    await settleLoads()
    fireEvent.click(screen.getByRole('button', { name: 'Close' }))
    expect(screen.getByText('Builder screen')).toBeInTheDocument()
  })

  it('closes on Escape', async () => {
    renderConnectWhatsAppPage()
    await settleLoads()
    fireEvent.keyDown(window, { key: 'Escape' })
    expect(screen.getByText('Builder screen')).toBeInTheDocument()
  })

  describe('WhatsApp Business (official API)', () => {
    it('installs, trusts, saves the token and phone number ID, then checks the connection', async () => {
      const setConfigSpy = vi.spyOn(samplePluginsBackend, 'setPluginConfig')
      renderConnectWhatsAppPage()
      fireEvent.click(screen.getByRole('radio', { name: /WhatsApp Business/ }))
      const permissions = await screen.findByRole('list', { name: 'What WhatsApp Cloud API asks for' })
      expect(permissions).toHaveTextContent('Connects to the internet')
      expect(permissions).toHaveTextContent('WHATSAPP_ACCESS_TOKEN')
      expect(screen.queryByRole('button', { name: 'Check connection' })).not.toBeInTheDocument()

      await installAndTrust('WhatsApp Cloud API')
      expect(screen.getByText(/Trusting gives WhatsApp Cloud API its settings and secrets in plain text/)).toBeInTheDocument()
      expect(screen.getByLabelText(/^Access token/)).toHaveAttribute('type', 'password')
      await saveSetting(/^Access token/, '[ACCESS TOKEN]', 'WHATSAPP_ACCESS_TOKEN')
      await saveSetting(/^Phone number ID/, '[PHONE NUMBER ID]', 'WHATSAPP_PHONE_NUMBER_ID')
      expect(setConfigSpy).toHaveBeenCalledWith('whatsapp-api', 'WHATSAPP_ACCESS_TOKEN', '[ACCESS TOKEN]')
      expect(screen.getByLabelText(/^Access token/)).toHaveValue('')

      fireEvent.click(screen.getByRole('button', { name: 'Check connection' }))
      expect(await screen.findByText('Connected to WhatsApp Business as [BUSINESS NAME]')).toBeInTheDocument()
    })

    it('shows why the connection check failed', async () => {
      vi.spyOn(samplePluginsBackend, 'runPluginAction').mockRejectedValue(new BackendError('workflow', 'Invalid OAuth access token'))
      renderConnectWhatsAppPage()
      fireEvent.click(screen.getByRole('radio', { name: /WhatsApp Business/ }))
      await installAndTrust('WhatsApp Cloud API')
      await saveSetting(/^Access token/, '[ACCESS TOKEN]', 'WHATSAPP_ACCESS_TOKEN')
      await saveSetting(/^Phone number ID/, '[PHONE NUMBER ID]', 'WHATSAPP_PHONE_NUMBER_ID')
      fireEvent.click(screen.getByRole('button', { name: 'Check connection' }))
      expect(await screen.findByRole('alert')).toHaveTextContent('Could not connect: Invalid OAuth access token')
    })

    it('explains a failed install', async () => {
      vi.spyOn(samplePluginsBackend, 'installPlugin').mockRejectedValue(new BackendError('internal', 'Checksum mismatch'))
      renderConnectWhatsAppPage()
      fireEvent.click(screen.getByRole('radio', { name: /WhatsApp Business/ }))
      fireEvent.click(await screen.findByRole('button', { name: 'Install WhatsApp Cloud API' }))
      expect(await screen.findByRole('alert')).toHaveTextContent('Could not install WhatsApp Cloud API: Checksum mismatch')
    })

    it('asks with everything the package asks for when its catalog entry listed less, then installs', async () => {
      const install = vi.spyOn(samplePluginsBackend, 'installPlugin')
      const listCatalog = samplePluginsBackend.listPluginCatalog
      vi.spyOn(samplePluginsBackend, 'listPluginCatalog').mockImplementation(async (refresh) => {
        const catalog = await listCatalog(refresh)
        return { ...catalog, plugins: catalog.plugins.map((entry) => (entry.name === 'whatsapp-api' ? { ...entry, permissions: { network: true, secrets: true, env: [] } } : entry)) }
      })
      renderConnectWhatsAppPage()
      fireEvent.click(screen.getByRole('radio', { name: /WhatsApp Business/ }))
      fireEvent.click(await screen.findByRole('button', { name: 'Install WhatsApp Cloud API' }))

      const dialog = await screen.findByRole('dialog', { name: /Install WhatsApp Cloud API v/ })
      expect(dialog).toHaveTextContent('WHATSAPP_PHONE_NUMBER_ID')
      fireEvent.click(within(dialog).getByRole('button', { name: 'Approve and install' }))
      expect(await screen.findByRole('checkbox', { name: 'Trust WhatsApp Cloud API' })).toBeInTheDocument()
      expect(install.mock.calls[1]?.[1]?.env).toContain('WHATSAPP_PHONE_NUMBER_ID')
    })
  })

  describe('Personal WhatsApp (QR)', () => {
    it('warns about the Terms of Service before anything else', async () => {
      renderConnectWhatsAppPage()
      await settleLoads()
      fireEvent.click(screen.getByRole('radio', { name: /Personal WhatsApp/ }))
      const warning = screen.getByRole('region', { name: 'Read this before linking a personal number' })
      expect(warning).toHaveTextContent("Automating a personal WhatsApp account breaks WhatsApp's Terms of Service")
      expect(warning).toHaveTextContent('can get your number banned')
      expect(warning).toHaveTextContent('Sends are rate limited and never retried')
      expect(warning).toHaveTextContent('use the official Cloud API')
    })

    it('installs, trusts, installs the browser runtime, links with the QR code and refreshes status', async () => {
      const runActionSpy = vi.spyOn(samplePluginsBackend, 'runPluginAction')
      renderConnectWhatsAppPage()
      fireEvent.click(screen.getByRole('radio', { name: /Personal WhatsApp/ }))
      expect(await screen.findByRole('list', { name: 'What WhatsApp Web asks for' })).toHaveTextContent('Needs the browser runtime')
      await installAndTrust('WhatsApp Web')

      fireEvent.click(await screen.findByRole('button', { name: 'Install browser runtime' }))
      const linkPanel = await screen.findByRole('region', { name: 'Link WhatsApp' })
      expect(linkPanel).toHaveTextContent('A window with a QR code opens. On your phone: WhatsApp → Settings → Linked devices → Link a device')
      // The link status is checked as soon as the panel shows.
      await waitFor(() => expect(within(linkPanel).getByRole('status')).toHaveTextContent('WhatsApp: Not linked'))
      expect(runActionSpy).toHaveBeenCalledWith('whatsapp-web', 'whatsapp-web.get_status', {})

      fireEvent.click(within(linkPanel).getByRole('button', { name: 'Link WhatsApp (scan QR code)' }))
      expect(await within(linkPanel).findByText('Linked')).toBeInTheDocument()
      expect(runActionSpy).toHaveBeenCalledWith('whatsapp-web', 'whatsapp-web.login', { timeout_seconds: 180 })

      fireEvent.click(within(linkPanel).getByRole('button', { name: 'Refresh status' }))
      await waitFor(() => expect(within(linkPanel).getByRole('status')).toHaveTextContent('WhatsApp: Linked · 0 sent today'))
    })

    it('skips the browser runtime step when it is installed already, and shows a failed login', async () => {
      setSampleBrowserRuntimeStatus('installed')
      vi.spyOn(samplePluginsBackend, 'runPluginAction').mockRejectedValue(new BackendError('workflow', 'Timed out waiting for the QR scan'))
      renderConnectWhatsAppPage()
      fireEvent.click(screen.getByRole('radio', { name: /Personal WhatsApp/ }))
      await installAndTrust('WhatsApp Web')
      expect(screen.queryByRole('button', { name: 'Install browser runtime' })).not.toBeInTheDocument()
      fireEvent.click(await screen.findByRole('button', { name: 'Link WhatsApp (scan QR code)' }))
      expect(await screen.findByRole('alert')).toHaveTextContent('Timed out waiting for the QR scan')
    })
  })
})

describe('ConnectWhatsAppPage for a real agent', () => {
  it('closes back to that agent, not the sample one', () => {
    render(
      <MemoryRouter initialEntries={[agentPath('connectWhatsApp', 'agent-42')]}>
        <Routes>
          <Route path={agentRoutePatterns.connectWhatsApp} element={<ConnectWhatsAppPage />} />
          <Route path={agentRoutePatterns.builder} element={<BuilderAgentIdProbe />} />
        </Routes>
      </MemoryRouter>,
    )
    fireEvent.click(screen.getByRole('button', { name: /Close/ }))
    expect(screen.getByText('Builder for agent-42')).toBeInTheDocument()
  })
})

function BuilderAgentIdProbe() {
  return <p>Builder for {useParams().agentId}</p>
}
