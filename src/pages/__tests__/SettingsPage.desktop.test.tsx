import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import type { AppSettings } from '@/api/appSettingsTypes'
import { BackendError } from '@/api/client'
import { SettingsPage } from '@/pages/SettingsPage'
import { LocaleRoot } from '@/i18n/LocaleRoot'
import { chooseOption, optionValues } from '@/test/selectUtils'

/**
 * The Settings screen inside the desktop app: every visible control is stored by the
 * backend, and the design's controls without a backend are hidden.
 */

/** No model connected yet: `get_default_model` answers `missing_credentials`. */
let noModelYet = false

const backendCalls: Array<{ command: string; commandArguments?: Record<string, unknown> }> = []
let storedSettings: AppSettings

function createStoredSettings(): AppSettings {
  return {
    openAtLogin: false,
    showInMenuBar: true,
    keepAwakeWhileRunning: true,
    keepAwakeOnlyOnPower: true,
    missedRunDefaultPolicy: 'run_once',
    runHistoryRetentionDays: 30,
    autoDownloadUpdates: true,
    autoUpdatePlugins: true,
    runLimits: { stepTimeoutSeconds: 120, runDurationMinutes: 30, maxStepAttempts: 10_000, maxNestingDepth: 8, maxParallelSteps: 64 },
    developerMode: false,
    language: null,
    pluginSearchEnabled: true,
    internalRecipients: [],
    recordRuns: false,
  }
}

function answerBackend(command: string, commandArguments?: Record<string, unknown>): unknown {
  backendCalls.push({ command, commandArguments })
  switch (command) {
    case 'get_app_settings':
      return { ...storedSettings }
    case 'update_app_settings':
      storedSettings = { ...(commandArguments?.settings as AppSettings) }
      return { ...storedSettings }
    case 'get_data_folder_path':
      return '/Users/[USER]/Library/Application Support/dev.graphrt.desktop'
    case 'list_provider_statuses':
      return [
        { provider: 'openai', configured: true, baseUrl: null },
        { provider: 'ollama', configured: true, baseUrl: 'http://localhost:11434' },
      ]
    case 'get_default_model':
      if (noModelYet) throw new BackendError('missing_credentials', 'not set up yet: an AI model')
      return { provider: 'openai', name: 'gpt-4o-mini' }
    case 'get_notification_preferences':
      return { kinds: [{ kind: 'run_failed', inbox: true, system: true }, { kind: 'daily_summary', inbox: true, system: false }] }
    case 'set_notification_preference':
      return { kinds: [{ kind: 'run_failed', inbox: true, system: true }, { kind: 'daily_summary', inbox: true, system: commandArguments?.system === true }] }
    case 'list_crash_reports':
      return []
    case 'get_crash_report_sharing':
      return false
    case 'set_crash_report_sharing':
      return commandArguments?.offersSharing
    default:
      return null
  }
}

vi.mock('@/api/client', async (importOriginal) => {
  const original = await importOriginal<typeof import('@/api/client')>()
  return {
    ...original,
    hasRealBackend: () => true,
    callBackend: async (command: string, commandArguments?: Record<string, unknown>) => answerBackend(command, commandArguments),
  }
})

vi.mock('@/host', async (importOriginal) => {
  const original = await importOriginal<typeof import('@/host')>()
  const desktopHost = { ...original.tauriHost, app: { version: async () => '0.1.0' } }
  return { ...original, getHost: () => desktopHost }
})

function renderSettingsPage() {
  return render(
    <MemoryRouter>
      <SettingsPage />
    </MemoryRouter>,
  )
}

describe('SettingsPage in the desktop app', () => {
  beforeEach(() => {
    storedSettings = createStoredSettings()
    backendCalls.length = 0
    noModelYet = false
  })

  it('hides the controls that have no backend', async () => {
    renderSettingsPage()
    await screen.findByRole('checkbox', { name: /Start graphrt when I log in/ })
    expect(screen.queryByRole('button', { name: 'Remote runner' })).not.toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Connect a server' })).not.toBeInTheDocument()
    expect(screen.queryByRole('combobox', { name: /If the main model fails/ })).not.toBeInTheDocument()
  })

  it('switches the language from General, stores it and stays on General', async () => {
    render(
      <LocaleRoot>
        <MemoryRouter>
          <SettingsPage />
        </MemoryRouter>
      </LocaleRoot>,
    )
    fireEvent.click(await screen.findByRole('button', { name: 'General' }))
    await chooseOption(screen.getByRole('combobox', { name: /Language/ }), 'Bahasa Indonesia')

    expect(await screen.findByRole('heading', { name: 'Pengaturan' })).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Umum', current: 'page' })).toBeInTheDocument()
    expect(screen.getByRole('combobox', { name: /Bahasa/ })).toHaveAttribute('data-value', 'Bahasa Indonesia')
    await waitFor(() => expect(storedSettings.language).toBe('id'))
  })

  it('follows the system by default and keeps a chosen appearance', async () => {
    localStorage.removeItem('graphrt.appearance')
    try {
      renderSettingsPage()
      fireEvent.click(await screen.findByRole('button', { name: 'General' }))
      const appearance = screen.getByRole('combobox', { name: /Appearance/ })
      expect(appearance).toHaveAttribute('data-value', 'Match the system')

      await chooseOption(appearance, 'Dark')
      expect(document.documentElement.dataset.theme).toBe('dark')
      expect(localStorage.getItem('graphrt.appearance')).toBe('dark')

      await chooseOption(screen.getByRole('combobox', { name: /Appearance/ }), 'Light')
      expect(document.documentElement.dataset.theme).toBeUndefined()
      expect(localStorage.getItem('graphrt.appearance')).toBe('light')
    } finally {
      localStorage.removeItem('graphrt.appearance')
      delete document.documentElement.dataset.theme
    }
  })

  it('shows the crash reports with the sharing opt-in stored by the backend', async () => {
    renderSettingsPage()
    expect(await screen.findByText(/graphrt sends no telemetry/)).toBeInTheDocument()
    const sharingToggle = await screen.findByRole('checkbox', { name: /Help improve graphrt: offer to share crash reports/ })
    expect(sharingToggle).not.toBeChecked()
    fireEvent.click(sharingToggle)
    await waitFor(() =>
      expect(backendCalls).toContainEqual({ command: 'set_crash_report_sharing', commandArguments: { offersSharing: true } }),
    )
    expect(await screen.findByText('No crash reports on this computer')).toBeInTheDocument()
  })

  it('shows the real data folder and version without claiming to be up to date', async () => {
    renderSettingsPage()
    expect(await screen.findByText('/Users/[USER]/Library/Application Support/dev.graphrt.desktop')).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'Show in Finder' }))
    await waitFor(() => expect(backendCalls.some((call) => call.command === 'reveal_data_folder')).toBe(true))
    fireEvent.click(screen.getByRole('button', { name: 'About' }))
    expect(await screen.findByText('Version 0.1.0')).toBeInTheDocument()
  })

  it('stores the retention through update_app_settings and a notification choice through its own command', async () => {
    renderSettingsPage()
    await chooseOption(await screen.findByRole('combobox', { name: /Keep run history for/ }), '90 days')
    await waitFor(() => expect(storedSettings.runHistoryRetentionDays).toBe(90))
    fireEvent.click(screen.getByRole('button', { name: 'Notifications' }))
    fireEvent.click(await screen.findByRole('checkbox', { name: 'Daily summary at 18:00: System notification' }))
    await waitFor(() =>
      expect(backendCalls).toContainEqual({ command: 'set_notification_preference', commandArguments: { kind: 'daily_summary', inbox: true, system: true } }),
    )
  })

  it('offers only models the app can use as the default', async () => {
    renderSettingsPage()
    const modelSelect = await screen.findByRole('combobox', { name: /Default AI model for new agents/ })
    expect(await optionValues(modelSelect)).toEqual(['openai:gpt-4o-mini', 'openai:gpt-5.4-mini'])
  })

  it('points to Connections instead of an error while no model is connected', async () => {
    noModelYet = true
    renderSettingsPage()
    expect(await screen.findByText('No AI model connected yet. Connect one and it becomes the default')).toBeInTheDocument()
    expect(screen.getByRole('link', { name: 'Connect a model' })).toHaveAttribute('href', '/connections/models')
    expect(screen.queryByText(/Could not load the AI models/)).not.toBeInTheDocument()
  })
})
