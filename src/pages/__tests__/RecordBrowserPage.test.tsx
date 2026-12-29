import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import type { Draft, LoginCheck, RecorderView } from '@/api/browserRecorderTypes'
import type { InstalledPlugin } from '@/api/pluginTypes'
import { RecordBrowserPage } from '../RecordBrowserPage'

/**
 * Record a browser task: the three steps (where, do the task, check and save), the live panel with
 * pause and "sensitive", the review of what the plugin recorded, and what leaves the page
 * for the backend. The recorder itself is the plugin's, so the backend is a script here.
 */

const calls: Array<{ command: string; args: Record<string, unknown> }> = []
let plugin: Partial<InstalledPlugin> | null
let view: RecorderView
let loginAnswers: LoginCheck[]
let failing: Record<string, string> = {}
let watchSupport: 'ready' | 'needs_update' | 'unavailable' = 'ready'
let browserStatus: 'installed' | 'not_installed' = 'installed'
let catalogEntry: Record<string, unknown> | null
/** What the package asks for when its catalog entry lists less (null: the entry is right). */
let packageAsks: { network: boolean; secrets: boolean; env: string[] } | null

const permissions = { network: true, secrets: true, env: ['BROWSER_AUTOMATION_ALLOWED_DOMAINS'] }

function recorderView(over: Partial<RecorderView> = {}): RecorderView {
  return { phase: 'recording', steps: [], inputs: [], warnings: [], elapsedSeconds: 0, stopReason: null, domains: ['tugas.example.com'], ...over }
}

const draft: Draft = {
  yaml: 'version: "1"\n',
  review: {
    steps: [
      { id: 's2', n: 2, op: 'type', target: 'Cari tugas', detail: null, fragile: false, input: 'cari_tugas' },
      { id: 's3', n: 3, op: 'click', target: 'Selesai', detail: null, fragile: true, input: null },
      { id: 's4', n: 4, op: 'press', target: null, detail: 'Escape', fragile: false, input: null },
    ],
    inputs: [{ name: 'cari_tugas', label: 'Cari tugas', secret: false, default: 'Laporan Q4' }],
    hosts: ['tugas.example.com'],
  },
  warnings: ['rapuh: periksa manual'],
  stopReason: null,
  name: 'Tandai tugas',
  domains: ['tugas.example.com'],
  profile: null,
}

vi.mock('@/api/client', async (importOriginal) => {
  const original = await importOriginal<typeof import('@/api/client')>()
  return {
    ...original,
    hasRealBackend: () => true,
    callBackend: async (command: string, args: Record<string, unknown> = {}) => {
      calls.push({ command, args })
      if (failing[command]) throw new Error(failing[command])
      switch (command) {
        case 'begin_browser_recording': {
          const request = args.request as { logInFirst: boolean }
          view = recorderView({ phase: request.logInFirst ? 'logging_in' : 'recording' })
          return view
        }
        case 'finish_browser_login':
          return loginAnswers.shift() ?? 'recording'
        case 'get_browser_recording':
        case 'pause_browser_recording':
        case 'resume_browser_recording':
        case 'mark_browser_step_sensitive':
          if (command === 'pause_browser_recording') view = { ...view, phase: 'paused' }
          if (command === 'resume_browser_recording') view = { ...view, phase: 'recording' }
          return view
        case 'stop_browser_recording':
          return draft
        case 'cancel_browser_recording':
          return null
        case 'save_browser_recording':
          return { id: 'agent-1', name: (args.request as { name: string }).name }
        case 'browser_watch_support':
          return watchSupport
        case 'list_installed_plugins':
          return plugin ? [plugin] : []
        case 'list_plugin_catalog':
          return { plugins: catalogEntry ? [catalogEntry] : [], generatedAt: null, fromCache: false, fetchedAt: null, fetchError: null }
        case 'plugin_browser_status':
          return browserStatus
        case 'node_runtime_info':
          return { status: 'installed', version: 'v22', pinnedVersion: '22', path: null, source: 'downloaded', removable: true, downloadable: true, browserStatus, browsersPath: '' }
        case 'install_plugin': {
          const approved = args.permissions as { env: string[] }
          if (packageAsks && !packageAsks.env.every((setting) => approved.env.includes(setting))) {
            throw new original.BackendError('plugin_asks_for_more', 'asks for more than you approved', { plugin: 'browser-automation', version: '0.1.0-experimental.4', requested: packageAsks })
          }
          plugin = { name: 'browser-automation', trusted: false, loadError: null, permissions: packageAsks ?? permissions }
          return plugin
        }
        case 'set_plugin_trusted':
          plugin = { ...plugin, trusted: true }
          return plugin
        case 'install_plugin_browser':
          browserStatus = 'installed'
          return null
        default:
          return command.startsWith('list_') ? [] : null
      }
    },
  }
})

vi.mock('@/api/browserRecorder', async (importOriginal) => {
  const original = await importOriginal<typeof import('@/api/browserRecorder')>()
  return { ...original, canRecordBrowser: () => true, findBrowserRecorderPlugin: async () => plugin as InstalledPlugin | null, getBrowserWatchSupport: async () => watchSupport }
})

function renderPage() {
  return render(
    <MemoryRouter>
      <RecordBrowserPage />
    </MemoryRouter>,
  )
}

function called(command: string) {
  return calls.filter((call) => call.command === command)
}

async function fillSetup(url = 'https://tugas.example.com/board') {
  fireEvent.change(await screen.findByRole('textbox', { name: 'Name of the agent' }), { target: { value: 'Tandai tugas' } })
  fireEvent.change(screen.getByLabelText('Page to start on'), { target: { value: url } })
}

beforeEach(() => {
  calls.length = 0
  failing = {}
  watchSupport = 'ready'
  browserStatus = 'installed'
  catalogEntry = {
    name: 'browser-automation',
    displayName: 'Browser Automation',
    version: '0.1.0-experimental.4',
    description: 'Act on allowlisted websites in a real Chromium.',
    permissions,
    needsBrowser: true,
    nodes: [],
    tools: [],
    readmeUrl: null,
    iconUrl: null,
    warning: 'Some sites forbid automation in their terms.',
    status: 'experimental',
    tosRisk: 'medium',
    sizeBytes: 1,
    source: 'official',
    publisher: 'graphrt',
    installedVersion: null,
    updateAvailable: false,
    updateNeedsApproval: false,
  }
  loginAnswers = []
  packageAsks = null
  plugin = { name: 'browser-automation', trusted: true, loadError: null }
  view = recorderView()
})

describe('RecordBrowserPage with a plugin that is too old', () => {
  it('says to update the plugin and offers no start', async () => {
    watchSupport = 'needs_update'
    renderPage()

    expect(await screen.findByText(/too old to record with a real pause/)).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Open the browser' })).not.toBeInTheDocument()
  })
})

describe('RecordBrowserPage setup', () => {
  it('follows the page address with the sites it may use and sends what the person confirmed', async () => {
    renderPage()
    await fillSetup('https://Tugas.Example.com/board?x=1')

    expect(screen.getByLabelText(/Sites it may use/)).toHaveValue('tugas.example.com')
    fireEvent.change(screen.getByLabelText(/Sites it may use/), { target: { value: 'tugas.example.com\n*.cdn.example.net' } })
    fireEvent.click(screen.getByRole('button', { name: 'Open the browser' }))

    await screen.findByRole('heading', { name: 'Do the task in the browser window' })
    expect(called('begin_browser_recording')[0]?.args.request).toEqual({
      name: 'Tandai tugas',
      url: 'https://Tugas.Example.com/board?x=1',
      domains: ['tugas.example.com', '*.cdn.example.net'],
      profile: null,
      logInFirst: false,
    })
  })

  it('shows the warning about site rules and what is never read', async () => {
    renderPage()
    expect(await screen.findByText(/whose rules allow automation/)).toBeInTheDocument()
    expect(screen.getByText(/Passwords, codes and card numbers are never read/)).toBeInTheDocument()
  })

  it('refuses a list that leaves out the start site, and does not open anything', async () => {
    renderPage()
    await fillSetup()
    fireEvent.change(screen.getByLabelText(/Sites it may use/), { target: { value: 'other.example.com' } })

    expect(screen.getByText('The list must include the site of the page above.')).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'Open the browser' }))
    expect(called('begin_browser_recording')).toHaveLength(0)
  })

  it('needs a name for the saved login', async () => {
    renderPage()
    await fillSetup()
    fireEvent.click(screen.getByRole('radio', { name: 'Log in now and save it' }))
    fireEvent.change(screen.getByLabelText(/Name of the saved login/), { target: { value: 'Dashboard Tugas' } })

    expect(screen.getByText('Use 1 to 40 lower-case letters, digits or -.')).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'Open the browser' }))
    expect(called('begin_browser_recording')).toHaveLength(0)
  })

  it('says what went wrong when the browser cannot be opened', async () => {
    failing = { begin_browser_recording: 'no screen' }
    renderPage()
    await fillSetup()
    fireEvent.click(screen.getByRole('button', { name: 'Open the browser' }))

    expect(await screen.findByText('Could not open the browser: no screen')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Open the browser' })).toBeEnabled()
  })

  it.each([
    [{ name: 'browser-automation', trusted: true, loadError: 'checksum mismatch' }, /could not start: checksum mismatch/],
  ])('does not offer the form when the plugin is %j', async (state, message) => {
    plugin = state
    renderPage()

    expect(await screen.findByText(message)).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Open the browser' })).not.toBeInTheDocument()
  })
})

describe('RecordBrowserPage getting the plugin ready', () => {
  it('installs it from the catalog with its browser, turns it on and goes on to the wizard', async () => {
    plugin = null
    browserStatus = 'not_installed'
    renderPage()

    // What the person approves is on screen: the experimental label, the catalog's warning, what it asks for, the download.
    expect(await screen.findByText('Install the Browser automation plugin')).toBeInTheDocument()
    expect(screen.getByText('Experimental')).toBeInTheDocument()
    expect(screen.getByText('Some sites forbid automation in their terms.')).toBeInTheDocument()
    expect(screen.getByText(/It asks for: internet, secrets/)).toBeInTheDocument()
    expect(screen.getByText(/about 150 MB/)).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Open the browser' })).not.toBeInTheDocument()

    fireEvent.click(await screen.findByRole('button', { name: 'Install and turn on' }))

    expect(await screen.findByRole('textbox', { name: 'Name of the agent' })).toBeInTheDocument()
    expect(called('install_plugin')[0]?.args).toMatchObject({ name: 'browser-automation', permissions })
    // The browser is downloaded for that plugin (not "any plugin that has Playwright"), then the plugin is trusted
    // with the permissions that were shown.
    expect(called('install_plugin_browser')[0]?.args).toEqual({ name: 'browser-automation' })
    expect(called('set_plugin_trusted')[0]?.args).toMatchObject({ name: 'browser-automation', trusted: true, permissions })
    const order = calls.map((call) => call.command)
    expect(order.indexOf('install_plugin')).toBeLessThan(order.indexOf('install_plugin_browser'))
    expect(order.indexOf('install_plugin_browser')).toBeLessThan(order.indexOf('set_plugin_trusted'))
  })

  it('goes on to the wizard after the person approves a package that asks for more than the catalog listed', async () => {
    plugin = null
    browserStatus = 'not_installed'
    packageAsks = { network: true, secrets: true, env: ['BROWSER_AUTOMATION_ALLOWED_DOMAINS', 'BROWSER_AUTOMATION_PROFILE_DIR'] }
    renderPage()
    fireEvent.click(await screen.findByRole('button', { name: 'Install and turn on' }))

    const dialog = await screen.findByRole('dialog')
    expect(dialog).toHaveTextContent('BROWSER_AUTOMATION_PROFILE_DIR')
    expect(called('set_plugin_trusted')).toHaveLength(0)
    fireEvent.click(within(dialog).getByRole('button', { name: 'Approve and install' }))

    expect(await screen.findByRole('textbox', { name: 'Name of the agent' })).toBeInTheDocument()
    expect(called('install_plugin')[1]?.args).toMatchObject({ permissions: packageAsks })
    expect(called('install_plugin_browser')).toHaveLength(1)
    // Turned on with what the person approved in the question, not the shorter catalog list.
    expect(called('set_plugin_trusted')[0]?.args).toMatchObject({ trusted: true, permissions: packageAsks })
  })

  it('keeps the plugin and says why the browser did not download, with a button to try again', async () => {
    plugin = null
    browserStatus = 'not_installed'
    failing = { install_plugin_browser: 'download failed: connection reset' }
    renderPage()
    fireEvent.click(await screen.findByRole('button', { name: 'Install and turn on' }))

    expect(await screen.findByText(/its browser \(Chromium\) could not be downloaded: download failed: connection reset/)).toBeInTheDocument()
    expect(screen.getByText(/did not download yet|is not downloaded yet/)).toBeInTheDocument()
    expect(called('set_plugin_trusted')).toHaveLength(1)
    expect(screen.queryByRole('button', { name: 'Open the browser' })).not.toBeInTheDocument()

    failing = {}
    fireEvent.click(screen.getByRole('button', { name: 'Download the browser' }))
    expect(await screen.findByRole('textbox', { name: 'Name of the agent' })).toBeInTheDocument()
    expect(called('install_plugin')).toHaveLength(1)
  })

  it('does not trust a plugin that did not install, and shows the error', async () => {
    plugin = null
    failing = { install_plugin: 'checksum mismatch' }
    renderPage()
    fireEvent.click(await screen.findByRole('button', { name: 'Install and turn on' }))

    expect(await screen.findByText(/checksum mismatch/)).toBeInTheDocument()
    expect(called('set_plugin_trusted')).toHaveLength(0)
    expect(called('install_plugin_browser')).toHaveLength(0)
    expect(screen.getByRole('button', { name: 'Install and turn on' })).toBeEnabled()
  })

  it('says so when the catalog does not list the plugin', async () => {
    plugin = null
    catalogEntry = null
    renderPage()

    expect(await screen.findByText(/does not list Browser automation/)).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Install and turn on' })).not.toBeInTheDocument()
  })

  it('asks the person to turn on an installed plugin that is not trusted', async () => {
    plugin = { name: 'browser-automation', trusted: false, loadError: null, permissions }
    renderPage()
    const turnOn = await screen.findByRole('button', { name: 'Turn it on' })
    // The button waits for the plugin list; a click before that does nothing.
    await waitFor(() => expect(turnOn).toBeEnabled())
    fireEvent.click(turnOn)

    expect(await screen.findByRole('textbox', { name: 'Name of the agent' })).toBeInTheDocument()
    expect(called('set_plugin_trusted')[0]?.args).toMatchObject({ trusted: true, permissions })
  })

  it('offers the browser download alone when the plugin is installed and trusted but has no browser yet', async () => {
    browserStatus = 'not_installed'
    renderPage()
    fireEvent.click(await screen.findByRole('button', { name: 'Download the browser' }))

    expect(await screen.findByRole('textbox', { name: 'Name of the agent' })).toBeInTheDocument()
    expect(called('install_plugin')).toHaveLength(0)
    expect(called('install_plugin_browser')).toHaveLength(1)
  })
})

describe('RecordBrowserPage login first', () => {
  it('waits for the window to be closed, then starts recording', async () => {
    loginAnswers = ['window_open', 'not_saved', 'recording']
    renderPage()
    await fillSetup()
    fireEvent.click(screen.getByRole('radio', { name: 'Log in now and save it' }))
    fireEvent.change(screen.getByLabelText(/Name of the saved login/), { target: { value: 'dashboard-tugas' } })
    fireEvent.click(screen.getByRole('button', { name: 'Open the browser' }))

    await screen.findByRole('heading', { name: 'Log in in the browser window' })
    expect(called('begin_browser_recording')[0]?.args.request).toMatchObject({ profile: 'dashboard-tugas', logInFirst: true })
    const done = () => screen.getByRole('button', { name: 'I logged in and closed the window' })
    fireEvent.click(done())
    expect(await screen.findByText(/still open/)).toBeInTheDocument()
    fireEvent.click(done())
    expect(await screen.findByText(/No login was saved/)).toBeInTheDocument()
    fireEvent.click(done())

    await screen.findByRole('heading', { name: 'Do the task in the browser window' })
  })
})

describe('RecordBrowserPage recording to saving', () => {
  beforeEach(() => {
    vi.useFakeTimers({ shouldAdvanceTime: true })
  })
  afterEach(() => {
    vi.useRealTimers()
  })

  async function startRecording() {
    const rendered = renderPage()
    await fillSetup()
    fireEvent.click(screen.getByRole('button', { name: 'Open the browser' }))
    await screen.findByRole('heading', { name: 'Do the task in the browser window' })
    return rendered
  }

  it('lists the steps as they come, marks one sensitive and pauses', async () => {
    await startRecording()
    expect(screen.getByText(/Nothing yet/)).toBeInTheDocument()

    view = recorderView({
      steps: [
        { n: 1, op: 'open', description: 'Open tugas.example.com/board', sensitive: false },
        { n: 2, op: 'type', description: 'Type in Cari tugas (••• 10 characters: Lap)', sensitive: false },
      ],
      elapsedSeconds: 75,
    })
    await act(async () => {
      await vi.advanceTimersByTimeAsync(1100)
    })

    const list = screen.getByRole('list', { name: 'What you did so far' })
    expect(within(list).getAllByRole('listitem')).toHaveLength(2)
    expect(screen.getByText('1:15')).toBeInTheDocument()
    // Only a typing step can be marked.
    expect(within(list).getAllByRole('button', { name: 'Mark as sensitive' })).toHaveLength(1)
    view = { ...view, steps: view.steps.map((step) => (step.n === 2 ? { ...step, sensitive: true } : step)) }
    fireEvent.click(within(list).getByRole('button', { name: 'Mark as sensitive' }))
    await waitFor(() => expect(called('mark_browser_step_sensitive')[0]?.args).toEqual({ n: 2, sensitive: true }))
    expect(await screen.findByText('Sensitive: its value is not kept')).toBeInTheDocument()

    fireEvent.click(screen.getByRole('button', { name: 'Pause' }))
    expect(await screen.findByRole('button', { name: 'Resume' })).toBeInTheDocument()
    expect(screen.getByText('Paused')).toBeInTheDocument()
    expect(screen.getByText(/nothing you do in the window is kept or read/)).toBeInTheDocument()
    expect(called('pause_browser_recording')).toHaveLength(1)
    fireEvent.click(screen.getByRole('button', { name: 'Resume' }))
    expect(await screen.findByRole('button', { name: 'Pause' })).toBeInTheDocument()
  })

  it('shows the plugin\'s warning about resuming on another page in the person\'s words', async () => {
    await startRecording()
    view = recorderView({ warnings: ['The recording was resumed on a different page than it was paused on: the workflow opens that page itself at this point.'] })
    await act(async () => {
      await vi.advanceTimersByTimeAsync(1100)
    })

    fireEvent.click(screen.getByText('Check these later'))
    expect(screen.getByText(/resumed on a different page than you paused on/)).toBeInTheDocument()
    expect(screen.queryByText(/The recording was resumed/)).not.toBeInTheDocument()
  })

  it('goes to the review when the window was closed', async () => {
    await startRecording()
    view = recorderView({ phase: 'ended', stopReason: 'the window was closed' })
    await act(async () => {
      await vi.advanceTimersByTimeAsync(1100)
    })

    expect(await screen.findByText('The browser window was closed. Continue to check what was recorded.')).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Pause' })).not.toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'Finish recording' }))
    await screen.findByRole('heading', { name: 'Check what was recorded' })
  })

  it('lists what the plugin recorded and saves what the person chose', async () => {
    await startRecording()
    fireEvent.click(screen.getByRole('button', { name: 'Finish recording' }))
    await screen.findByRole('heading', { name: 'Check what was recorded' })

    expect(screen.getByText('rapuh: periksa manual')).toBeInTheDocument()
    expect(screen.getByText('Type in “Cari tugas”')).toBeInTheDocument()
    expect(screen.getByText('Click “Selesai”')).toBeInTheDocument()
    expect(screen.getByText('Fragile: it may break when the page changes')).toBeInTheDocument()
    // Nothing is dropped for the person: the plugin never made a step while paused.
    expect(screen.getByText('Press Escape').closest('li')).not.toHaveTextContent('Removed')

    const clickRow = screen.getByText('Click “Selesai”').closest('li') as HTMLElement
    fireEvent.click(within(clickRow).getByRole('button', { name: 'Remove' }))
    fireEvent.click(screen.getByRole('checkbox', { name: 'Ask every time' }))
    fireEvent.change(screen.getByRole('textbox', { name: 'Name of the agent' }), { target: { value: 'Tandai selesai' } })
    fireEvent.click(screen.getByRole('button', { name: 'Save the agent' }))

    expect(await screen.findByText('Tandai selesai is ready')).toBeInTheDocument()
    expect(called('save_browser_recording')[0]?.args.request).toEqual({
      yaml: draft.yaml,
      name: 'Tandai selesai',
      removeSteps: ['s3'],
      secretInputs: ['cari_tugas'],
      allowDomains: ['tugas.example.com'],
    })
    expect(screen.getByRole('link', { name: /Try it/ })).toHaveAttribute('href', '/agents/agent-1/test')
    expect(screen.getByRole('link', { name: 'See the steps' })).toHaveAttribute('href', '/agents/agent-1/steps?tab=nodes')
  })

  it('does not widen the plugin site list when the box is unchecked', async () => {
    await startRecording()
    fireEvent.click(screen.getByRole('button', { name: 'Finish recording' }))
    await screen.findByRole('heading', { name: 'Check what was recorded' })

    fireEvent.click(screen.getByRole('checkbox', { name: /Let the agent act on tugas.example.com/ }))
    fireEvent.click(screen.getByRole('button', { name: 'Save the agent' }))

    await screen.findByText('Tandai tugas is ready')
    expect((called('save_browser_recording')[0]?.args.request as { allowDomains: string[] }).allowDomains).toEqual([])
  })

  it('shows why saving failed and keeps the review', async () => {
    failing = { save_browser_recording: 'unknown node type' }
    await startRecording()
    fireEvent.click(screen.getByRole('button', { name: 'Finish recording' }))
    await screen.findByRole('heading', { name: 'Check what was recorded' })
    fireEvent.click(screen.getByRole('button', { name: 'Save the agent' }))

    expect(await screen.findByText('Could not save the agent: unknown node type')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Save the agent' })).toBeEnabled()
  })

  it('discards the recording and closes the window', async () => {
    await startRecording()
    fireEvent.click(screen.getByRole('button', { name: 'Discard' }))

    await screen.findByRole('button', { name: 'Open the browser' })
    expect(called('cancel_browser_recording')).toHaveLength(1)
  })

  it('closes the window when the person leaves the page mid-recording', async () => {
    const { unmount } = await startRecording()
    unmount()

    expect(called('cancel_browser_recording')).toHaveLength(1)
  })
})
