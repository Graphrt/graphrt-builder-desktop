import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { BackendError } from '@/api/client'
import { sampleAppInfoBackend } from '@/api/sampleBackend/appInfo'
import { resetSampleAppSettings, sampleAppSettingsBackend } from '@/api/sampleBackend/appSettings'
import { resetSampleCredentials, sampleCredentialsBackend } from '@/api/sampleBackend/credentials'
import { resetSampleNotifications, sampleNotificationsBackend } from '@/api/sampleBackend/notifications'
import { SettingsPage } from '@/pages/SettingsPage'
import { chooseOption, optionValues } from '@/test/selectUtils'

function renderSettingsPage() {
  return render(
    <MemoryRouter>
      <SettingsPage />
    </MemoryRouter>,
  )
}

describe('SettingsPage', () => {
  beforeEach(() => {
    resetSampleAppSettings()
    resetSampleCredentials()
    resetSampleNotifications()
  })
  afterEach(() => vi.restoreAllMocks())

  it('shows loading, then the Runner section with the saved preferences', async () => {
    renderSettingsPage()
    expect(screen.getByRole('heading', { level: 1, name: 'Settings' })).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Runner' })).toHaveAttribute('aria-current', 'page')
    expect(screen.getByRole('status')).toHaveTextContent('Loading settings')
    expect(await screen.findByRole('checkbox', { name: /Start graphrt when I log in/ })).toBeChecked()
    expect(screen.getByRole('heading', { name: 'Privacy and data' })).toBeInTheDocument()
    expect(screen.getByRole('combobox', { name: /If a scheduled run was missed/ })).toHaveAttribute('data-value', 'Run it once when the computer wakes')
  })

  it('shows an error with a retry when the preferences cannot load', async () => {
    vi.spyOn(sampleAppSettingsBackend, 'getAppSettings').mockRejectedValueOnce(new BackendError('database', 'disk is full'))
    renderSettingsPage()
    expect(await screen.findByRole('alert')).toHaveTextContent('disk is full')
    fireEvent.click(screen.getByRole('button', { name: 'Try again' }))
    expect(await screen.findByRole('checkbox', { name: /Show in the menu bar/ })).toBeChecked()
  })

  it('saves a toggle to the backend', async () => {
    const updateSpy = vi.spyOn(sampleAppSettingsBackend, 'updateAppSettings')
    renderSettingsPage()
    fireEvent.click(await screen.findByRole('checkbox', { name: /Show in the menu bar/ }))
    expect(screen.getByRole('checkbox', { name: /Show in the menu bar/ })).not.toBeChecked()
    await waitFor(() => expect(updateSpy).toHaveBeenCalledWith(expect.objectContaining({ showInMenuBar: false, openAtLogin: true })))
    expect((await sampleAppSettingsBackend.getAppSettings()).showInMenuBar).toBe(false)
  })

  it('saves the missed-run policy', async () => {
    renderSettingsPage()
    await chooseOption(await screen.findByRole('combobox', { name: /If a scheduled run was missed/ }), 'Skip it')
    await waitFor(async () => expect((await sampleAppSettingsBackend.getAppSettings()).missedRunDefaultPolicy).toBe('skip'))
  })

  it('saves the notification choices per kind and keeps the others', async () => {
    renderSettingsPage()
    await screen.findByRole('checkbox', { name: /Start graphrt when I log in/ })
    fireEvent.click(screen.getByRole('button', { name: 'Notifications' }))
    fireEvent.click(await screen.findByRole('checkbox', { name: 'A run fails: System notification' }))
    await waitFor(async () => {
      const saved = await sampleNotificationsBackend.getNotificationPreferences()
      expect(saved.kinds.find((entry) => entry.kind === 'run_failed')).toEqual({ kind: 'run_failed', inbox: true, system: false })
    })
    expect(screen.getByRole('checkbox', { name: 'An agent needs my approval: System notification' })).toBeChecked()
    expect(screen.getByRole('checkbox', { name: 'A run finishes: System notification' })).not.toBeChecked()
  })

  it('puts a toggle back and explains when saving fails', async () => {
    vi.spyOn(sampleAppSettingsBackend, 'updateAppSettings').mockRejectedValueOnce(new BackendError('database', 'disk is full'))
    renderSettingsPage()
    fireEvent.click(await screen.findByRole('checkbox', { name: /Keep the computer awake/ }))
    expect(await screen.findByRole('alert')).toHaveTextContent('Could not save the change: disk is full')
    expect(screen.getByRole('checkbox', { name: /Keep the computer awake/ })).toBeChecked()
  })

  it('keeps local-only values after switching sections', async () => {
    renderSettingsPage()
    await chooseOption(await screen.findByRole('combobox', { name: /If the main model fails/ }), 'Pause and tell me')
    fireEvent.click(screen.getByRole('button', { name: 'Notifications' }))
    expect(screen.queryByRole('heading', { name: 'Runner' })).not.toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'Runner' }))
    expect(await screen.findByRole('combobox', { name: /If the main model fails/ })).toHaveAttribute('data-value', 'Pause and tell me')
  })

  it('exports every agent to the Downloads folder', async () => {
    const exportSpy = vi.spyOn(sampleAppSettingsBackend, 'exportAgents')
    renderSettingsPage()
    fireEvent.click(await screen.findByRole('button', { name: 'Export all agents' }))
    expect(await screen.findByRole('status')).toHaveTextContent(/Exported 6 agents to ~\/Downloads\/graphrt-agents-.*\.json/)
    expect(exportSpy).toHaveBeenCalledWith(expect.stringMatching(/graphrt-agents-\d{4}-\d{2}-\d{2}\.json$/))
  })

  it('asks before deleting all data, then deletes with the keys', async () => {
    const deleteSpy = vi.spyOn(sampleAppSettingsBackend, 'deleteAllData')
    renderSettingsPage()
    fireEvent.click(await screen.findByRole('button', { name: 'Delete all data' }))
    expect(screen.getByRole('alert')).toHaveTextContent('This cannot be undone')
    expect(deleteSpy).not.toHaveBeenCalled()

    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }))
    expect(screen.queryByRole('alert')).not.toBeInTheDocument()

    fireEvent.click(screen.getByRole('button', { name: 'Delete all data' }))
    expect(screen.getByRole('checkbox', { name: /Also remove saved API keys/ })).toBeChecked()
    fireEvent.click(screen.getByRole('button', { name: 'Delete everything' }))
    expect(await screen.findByRole('status')).toHaveTextContent('Deleted 6 agents, their runs and schedules and the saved keys')
    expect(deleteSpy).toHaveBeenCalledWith(true)
  })

  it('can delete data but keep the keys', async () => {
    const deleteSpy = vi.spyOn(sampleAppSettingsBackend, 'deleteAllData')
    renderSettingsPage()
    fireEvent.click(await screen.findByRole('button', { name: 'Delete all data' }))
    fireEvent.click(screen.getByRole('checkbox', { name: /Also remove saved API keys/ }))
    fireEvent.click(screen.getByRole('button', { name: 'Delete everything' }))
    expect(await screen.findByRole('status')).not.toHaveTextContent('keys')
    expect(deleteSpy).toHaveBeenCalledWith(false)
  })

  it('saves how long run history is kept, including forever', async () => {
    renderSettingsPage()
    const retentionSelect = await screen.findByRole('combobox', { name: /Keep run history for/ })
    expect(retentionSelect).toHaveAttribute('data-value', '30 days')
    await chooseOption(retentionSelect, 'Forever')
    await waitFor(async () => expect((await sampleAppSettingsBackend.getAppSettings()).runHistoryRetentionDays).toBeNull())
    await chooseOption(screen.getByRole('combobox', { name: /Keep run history for/ }), '90 days')
    await waitFor(async () => expect((await sampleAppSettingsBackend.getAppSettings()).runHistoryRetentionDays).toBe(90))
  })

  it('changes the default model among the providers that have a key', async () => {
    const setDefaultSpy = vi.spyOn(sampleCredentialsBackend, 'setDefaultModel')
    await sampleCredentialsBackend.setApiKey('anthropic', 'sk-ant')
    renderSettingsPage()
    const modelSelect = await screen.findByRole('combobox', { name: /Default AI model for new agents/ })
    expect(modelSelect).toHaveAttribute('data-value', 'openai:gpt-4o-mini')
    // Every model each connected provider reports, the default's provider first.
    await waitFor(async () => expect(await optionValues(modelSelect)).toContain('anthropic:claude-opus-5-5'))
    const values = await optionValues(modelSelect)
    expect(values.slice(0, 2)).toEqual(['openai:gpt-4.1', 'openai:gpt-4.1-mini'])
    expect(values).toContain('openai:gpt-4o-mini')
    await chooseOption(modelSelect, 'anthropic:claude-opus-5-5')
    await waitFor(() => expect(setDefaultSpy).toHaveBeenCalledWith({ provider: 'anthropic', name: 'claude-opus-5-5' }))
    await waitFor(() => expect(screen.getByRole('combobox', { name: /Default AI model for new agents/ })).toHaveAttribute('data-value', 'anthropic:claude-opus-5-5'))
  })

  it('opens the data folder and explains when it cannot', async () => {
    const revealSpy = vi.spyOn(sampleAppInfoBackend, 'revealDataFolder')
    renderSettingsPage()
    expect(await screen.findByText('~/Library/Application Support/graphrt')).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'Show in Finder' }))
    expect(await screen.findByText('Opened the data folder in Finder')).toBeInTheDocument()
    expect(revealSpy).toHaveBeenCalled()

    revealSpy.mockRejectedValueOnce(new BackendError('not_found', 'the folder does not exist'))
    fireEvent.click(screen.getByRole('button', { name: 'Show in Finder' }))
    expect(await screen.findByText(/Could not open the data folder: the folder does not exist/)).toBeInTheDocument()
  })

  it('names the system tray and File Explorer on Windows', async () => {
    const userAgentSpy = vi.spyOn(window.navigator, 'userAgent', 'get').mockReturnValue('Mozilla/5.0 (Windows NT 10.0; Win64; x64)')
    renderSettingsPage()
    expect(await screen.findByRole('checkbox', { name: /Show in the system tray/ })).toBeChecked()
    fireEvent.click(screen.getByRole('button', { name: 'Show in File Explorer' }))
    expect(await screen.findByText('Opened the data folder in File Explorer')).toBeInTheDocument()
    userAgentSpy.mockRestore()
  })

  it('shows the app version in About', async () => {
    renderSettingsPage()
    fireEvent.click(screen.getByRole('button', { name: 'About' }))
    expect(await screen.findByText('Version 0.9.0 · up to date')).toBeInTheDocument()
  })

  it('opens the remote runner section from the promo card', async () => {
    renderSettingsPage()
    fireEvent.click(await screen.findByRole('button', { name: 'Connect a server' }))
    expect(screen.getByRole('heading', { name: 'Remote runner' })).toBeInTheDocument()
  })

  it('switches automatic plugin updates off under Updates', async () => {
    const updateSpy = vi.spyOn(sampleAppSettingsBackend, 'updateAppSettings')
    renderSettingsPage()
    fireEvent.click(await screen.findByRole('button', { name: 'Updates' }))
    const toggle = await screen.findByRole('checkbox', { name: /Automatically update plugins/ })
    expect(toggle).toBeChecked()
    fireEvent.click(toggle)
    await waitFor(() => expect(updateSpy).toHaveBeenCalledWith(expect.objectContaining({ autoUpdatePlugins: false })))
    expect((await sampleAppSettingsBackend.getAppSettings()).autoUpdatePlugins).toBe(false)
  })

  it('switches the marketplace plugin search off under Privacy and data', async () => {
    const updateSpy = vi.spyOn(sampleAppSettingsBackend, 'updateAppSettings')
    renderSettingsPage()
    const toggle = await screen.findByRole('checkbox', { name: /Find plugins with the Graphrt marketplace/ })
    expect(toggle).toBeChecked()
    expect(screen.getByText(/up to 300 characters/)).toBeInTheDocument()
    fireEvent.click(toggle)
    await waitFor(() => expect(updateSpy).toHaveBeenCalledWith(expect.objectContaining({ pluginSearchEnabled: false })))
    expect((await sampleAppSettingsBackend.getAppSettings()).pluginSearchEnabled).toBe(false)
  })

  it('saves the team recipients when the field is left', async () => {
    const updateSpy = vi.spyOn(sampleAppSettingsBackend, 'updateAppSettings')
    renderSettingsPage()
    const field = await screen.findByRole('textbox', { name: /Your team/ })
    expect(field).toHaveValue('')
    fireEvent.change(field, { target: { value: ' acme.test, #finance ,, ' } })
    fireEvent.blur(field)
    await waitFor(() => expect(updateSpy).toHaveBeenCalledWith(expect.objectContaining({ internalRecipients: ['acme.test', '#finance'] })))
    // Leaving it again unchanged does not save.
    await waitFor(() => expect(field).toHaveValue('acme.test, #finance'))
    fireEvent.blur(field)
    expect(updateSpy).toHaveBeenCalledTimes(1)
  })

  it('keeps what was typed when the recipients cannot be saved', async () => {
    vi.spyOn(sampleAppSettingsBackend, 'updateAppSettings').mockRejectedValueOnce(
      new BackendError('invalid_input', 'gmail.com is a public mail service'),
    )
    renderSettingsPage()
    const field = await screen.findByRole('textbox', { name: /Your team/ })
    fireEvent.change(field, { target: { value: 'gmail.com' } })
    fireEvent.keyDown(field, { key: 'Enter' })
    expect(await screen.findByRole('alert')).toHaveTextContent('public mail service')
    expect(field).toHaveValue('gmail.com')
  })
})
