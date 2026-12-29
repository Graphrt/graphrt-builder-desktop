import { fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import type { FailedRunReport } from '@/api/problemTypes'
import { resetSampleProblemReports, sampleOpenedReportLinks } from '@/api/sampleBackend/problemReport'
import { resetSampleProblems, sampleFailedRunId, sampleProblemsBackend } from '@/api/sampleBackend/problems'
import { AppErrorBoundary } from '@/components/errors/AppErrorBoundary'
import { Sidebar } from '@/components/layout/Sidebar'
import { setHostKindForTests } from '@/host'
import { setLocale } from '@/i18n'
import { ErrorStatesPage } from '@/pages/ErrorStatesPage'
import { AboutSection } from '@/pages/settings/SettingsSections'
import { routePaths } from '@/routes'
import { ReportProblem } from './ReportProblem'

/**
 * "Report a problem" from each place it sits, against the browser preview's pretend desktop app
 * (`src/api/sampleBackend/problemReport.ts`), which builds the same links as the Rust side. Each
 * test reads the exact link the person's browser would get.
 */

const FORM = 'https://console.graphrt.com/report#produk=desktop&versi=0.4.13&sistem=Linux&arsitektur=x86_64'
/** The fields the report form takes from the desktop app; anything else in a link is a leak. */
const ALLOWED_KEYS = ['produk', 'versi', 'sistem', 'arsitektur', 'layar', 'nomor_crash']

/** What a person's data looks like in this app: none of it may reach a link. */
const PRIVATE_WORDS = [
  'Invoice for PT Maju Jaya',
  'invoice-for-pt-maju-jaya',
  'Write a polite reminder',
  'laporan-keuangan.xlsx',
  'budi',
  '/home/',
  'C:\\Users',
  'sk-proj-',
  'jane@example.com',
  'Team Rahasia',
  'invalid_grant',
  'connection refused',
  'run-7f3a',
]

function fragmentOf(link: string): URLSearchParams {
  return new URLSearchParams(link.slice(link.indexOf('#') + 1))
}

function expectNoPrivateWords(link: string) {
  const decoded = decodeURIComponent(link)
  for (const word of PRIVATE_WORDS) expect(decoded).not.toContain(word)
}

function lastLink(): string {
  const links = sampleOpenedReportLinks()
  expect(links.length).toBeGreaterThan(0)
  return links[links.length - 1]
}

async function chooseFrom(button: HTMLElement, choice: RegExp | string) {
  fireEvent.click(button)
  const menu = await screen.findByRole('menu')
  fireEvent.click(within(menu).getByRole('menuitem', { name: choice }))
  await waitFor(() => expect(screen.queryByRole('menu')).not.toBeInTheDocument())
}

const privateFailedRun: FailedRunReport = {
  runId: 'run-7f3a',
  agentId: 'invoice-for-pt-maju-jaya',
  agentName: 'Invoice for PT Maju Jaya',
  status: 'failed',
  startedAt: '2026-11-17T00:00:00Z',
  title: 'Could not open laporan-keuangan.xlsx',
  explanation: 'Write a polite reminder to jane@example.com failed: connection refused',
  fixSteps: ['Check /home/budi/Documents and C:\\Users\\budi'],
  fixAction: null,
  steps: [{ id: 'send', name: 'Send to Team Rahasia', state: 'failed', note: 'sk-proj-abcdef0123456789' }],
  failedStepId: 'send',
  technicalDetails: 'error: invalid_grant (sk-proj-abcdef0123456789) for jane@example.com',
  retry: { canRetry: true, reason: null },
}

describe('Report a problem', () => {
  beforeEach(() => {
    resetSampleProblemReports()
    resetSampleProblems()
  })
  afterEach(() => {
    vi.restoreAllMocks()
    setHostKindForTests(null)
    setLocale('en')
    window.location.hash = ''
  })

  it('sits in the sidebar right above Settings, with New agent and Settings still there', async () => {
    render(
      <MemoryRouter initialEntries={['/agents/invoice-for-pt-maju-jaya/test-result?runId=run-7f3a']}>
        <Sidebar />
      </MemoryRouter>,
    )
    const nav = screen.getByRole('navigation', { name: 'Main' })
    const report = within(nav).getByRole('button', { name: 'Report a problem' })
    const settings = within(nav).getByRole('link', { name: 'Settings' })
    expect(within(nav).getByRole('link', { name: 'New agent' })).toBeInTheDocument()
    expect(report.compareDocumentPosition(settings) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()
    expect(report.closest('.shrink-0')).toBe(settings.closest('.shrink-0'))

    await chooseFrom(report, /Open the report form/)
    expect(lastLink()).toBe(`${FORM}&layar=%2Fagents%2F%3AagentId%2Ftest-result`)
    expectNoPrivateWords(lastLink())
  })

  it('opens from About with the Settings screen', async () => {
    render(
      <MemoryRouter initialEntries={[routePaths.settings]}>
        <AboutSection appInfo={{ version: '0.4.13', dataFolderPath: '/home/budi/.local/share/graphrt', updateStatus: null }} appSettings={null} updateAppSetting={vi.fn()} />
      </MemoryRouter>,
    )
    await chooseFrom(screen.getByRole('button', { name: 'Report a problem' }), /Open the report form/)
    expect(lastLink()).toBe(`${FORM}&layar=%2Fsettings`)
    expectNoPrivateWords(lastLink())
  })

  it('opens from the error screen with the pattern of the broken screen, not its address', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => {})
    function BrokenScreen(): never {
      throw new Error('Cannot read laporan-keuangan.xlsx for jane@example.com')
    }
    window.location.hash = '#/agents/invoice-for-pt-maju-jaya/steps?ask=Write%20a%20polite%20reminder'
    render(
      <AppErrorBoundary onReload={vi.fn()}>
        <BrokenScreen />
      </AppErrorBoundary>,
    )
    await chooseFrom(screen.getByRole('button', { name: 'Report a problem' }), /Open the report form/)
    expect(lastLink()).toBe(`${FORM}&layar=%2Fagents%2F%3AagentId%2Fsteps`)
    expectNoPrivateWords(lastLink())
  })

  it('opens from a failed run with only the name of the screen', async () => {
    vi.spyOn(sampleProblemsBackend, 'getFailedRunReport').mockResolvedValue(privateFailedRun)
    render(
      <MemoryRouter initialEntries={[`${routePaths.errorStates}?runId=run-7f3a`]}>
        <ErrorStatesPage />
      </MemoryRouter>,
    )
    expect(await screen.findByRole('heading', { level: 1, name: privateFailedRun.title })).toBeInTheDocument()
    const panel = screen.getByRole('region', { name: privateFailedRun.title })
    await chooseFrom(within(panel).getByRole('button', { name: 'Report a problem' }), /Open the report form/)
    const link = lastLink()
    expect(link).toBe(`${FORM}&layar=%2Fruns%2Fproblems`)
    expect([...fragmentOf(link).keys()]).toEqual(['produk', 'versi', 'sistem', 'arsitektur', 'layar'])
    expectNoPrivateWords(link)
  })

  it('sends people without a Graphrt account to an email with the details filled in', async () => {
    render(
      <MemoryRouter initialEntries={[routePaths.runs]}>
        <ReportProblem appearance="button" />
      </MemoryRouter>,
    )
    await chooseFrom(screen.getByRole('button', { name: 'Report a problem' }), /Send by email/)
    const link = lastLink()
    expect(link.startsWith('mailto:hello@graphrt.com?subject=Problem%20report&body=')).toBe(true)
    const body = decodeURIComponent(link.split('&body=')[1])
    expect(body).toBe('What happened:\n\n\nProduct: Graphrt Desktop\nApp version: 0.4.13\nSystem: Linux\nArchitecture: x86_64\nPage: /runs')
  })

  it('writes the email in Indonesian when the app is in Indonesian', async () => {
    setLocale('id')
    render(
      <MemoryRouter initialEntries={[routePaths.home]}>
        <ReportProblem appearance="button" />
      </MemoryRouter>,
    )
    await chooseFrom(screen.getByRole('button', { name: 'Laporkan masalah' }), /Kirim lewat email/)
    expect(decodeURIComponent(lastLink())).toContain('subject=Laporan masalah&body=Yang terjadi:\n\n\nProduk: Graphrt Desktop\nVersi aplikasi: 0.4.13')
  })

  it('copies the details for later when there is no internet', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined)
    Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true })
    render(
      <MemoryRouter initialEntries={['/knowledge/kb-budi-private']}>
        <ReportProblem appearance="button" />
      </MemoryRouter>,
    )
    await chooseFrom(screen.getByRole('button', { name: 'Report a problem' }), /Copy details/)
    expect(await screen.findByRole('status')).toHaveTextContent('Details copied')
    expect(sampleOpenedReportLinks()).toEqual([])
    const copied = writeText.mock.calls[0][0] as string
    expect(copied).toBe(
      [
        'Graphrt problem report',
        'Product: Graphrt Desktop',
        'App version: 0.4.13',
        'System: Linux',
        'Architecture: x86_64',
        'Page: /knowledge/:knowledgeBaseId',
        '',
        `Report form: ${FORM}&layar=%2Fknowledge%2F%3AknowledgeBaseId`,
        'Email: hello@graphrt.com',
      ].join('\n'),
    )
    expectNoPrivateWords(copied)
  })

  it('offers the public GitHub issue last, saying everyone can read it', async () => {
    render(
      <MemoryRouter initialEntries={[routePaths.home]}>
        <ReportProblem appearance="button" />
      </MemoryRouter>,
    )
    fireEvent.click(screen.getByRole('button', { name: 'Report a problem' }))
    const items = within(await screen.findByRole('menu')).getAllByRole('menuitem')
    expect(items.map((item) => item.textContent)).toEqual([
      expect.stringContaining('Open the report form'),
      expect.stringContaining('Send by email'),
      expect.stringContaining('Copy details'),
      expect.stringContaining('Everyone can read GitHub issues'),
    ])
  })

  it('leaves the screen out on an address that is not a screen of the app', async () => {
    render(
      <MemoryRouter initialEntries={['/Users/budi/Invoice for PT Maju Jaya']}>
        <ReportProblem appearance="button" />
      </MemoryRouter>,
    )
    await chooseFrom(screen.getByRole('button', { name: 'Report a problem' }), /Open the report form/)
    expect(lastLink()).toBe(FORM)
  })

  it('never puts a field the form does not know in the link, from any screen', async () => {
    const { rerender } = render(<div />)
    for (const path of ['/agents/invoice-for-pt-maju-jaya/online', '/plugins/budi-private-plugin', '/skills/view/jane@example.com', '/inbox/conversation?id=run-7f3a']) {
      rerender(
        <MemoryRouter key={path} initialEntries={[path]}>
          <ReportProblem appearance="button" />
        </MemoryRouter>,
      )
      await chooseFrom(screen.getByRole('button', { name: 'Report a problem' }), /Open the report form/)
      const link = lastLink()
      for (const key of fragmentOf(link).keys()) expect(ALLOWED_KEYS).toContain(key)
      expectNoPrivateWords(link)
    }
  })

  describe('in Graphrt Studio', () => {
    beforeEach(() => setHostKindForTests('web'))

    /** What the page asks the browser for: links it clicks, and whether it leaves the page itself. */
    function watchTheBrowser() {
      const clicked: Array<{ href: string; target: string; rel: string }> = []
      vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(function (this: HTMLAnchorElement) {
        clicked.push({ href: this.href, target: this.target, rel: this.rel })
      })
      // With `noopener` the standard has window.open answer null even when the tab opened.
      const open = vi.spyOn(window, 'open').mockReturnValue(null)
      return { clicked, open }
    }

    it('opens the form as Studio in a new tab, with only the screen, and stays on the page', async () => {
      const browser = watchTheBrowser()
      const pageBefore = window.location.href
      render(
        <MemoryRouter initialEntries={['/agents/invoice-for-pt-maju-jaya/steps']}>
          <ReportProblem appearance="button" />
        </MemoryRouter>,
      )
      await chooseFrom(screen.getByRole('button', { name: 'Report a problem' }), /Open the report form/)
      expect(browser.clicked).toEqual([
        { href: 'https://console.graphrt.com/report#produk=studio&layar=%2Fagents%2F%3AagentId%2Fsteps', target: '_blank', rel: 'noopener noreferrer' },
      ])
      expect(browser.open).not.toHaveBeenCalled()
      expect(window.location.href).toBe(pageBefore)
      expect(sampleOpenedReportLinks()).toEqual([])
    })

    it('hands the email to the mail app without leaving the page', async () => {
      const browser = watchTheBrowser()
      const pageBefore = window.location.href
      render(
        <MemoryRouter initialEntries={[routePaths.runs]}>
          <ReportProblem appearance="button" />
        </MemoryRouter>,
      )
      await chooseFrom(screen.getByRole('button', { name: 'Report a problem' }), /Send by email/)
      expect(browser.clicked).toHaveLength(1)
      expect(browser.clicked[0].href.startsWith('mailto:hello@graphrt.com?subject=Problem%20report&body=')).toBe(true)
      expect(browser.clicked[0].target).toBe('')
      expect(window.location.href).toBe(pageBefore)
    })

    it('says only the page is filled in', async () => {
      render(
        <MemoryRouter initialEntries={[routePaths.home]}>
          <ReportProblem appearance="button" />
        </MemoryRouter>,
      )
      fireEvent.click(screen.getByRole('button', { name: 'Report a problem' }))
      const menu = await screen.findByRole('menu')
      expect(within(menu).getByText('In your browser, with your Graphrt account. The page is filled in.')).toBeInTheDocument()
      expect(within(menu).queryByText(/Version/)).not.toBeInTheDocument()
    })

    it('has no GitHub issue of the desktop repository', async () => {
      render(
        <MemoryRouter initialEntries={[routePaths.home]}>
          <ReportProblem appearance="button" />
        </MemoryRouter>,
      )
      fireEvent.click(screen.getByRole('button', { name: 'Report a problem' }))
      const menu = await screen.findByRole('menu')
      expect(within(menu).getAllByRole('menuitem')).toHaveLength(3)
      expect(within(menu).queryByText(/GitHub/)).not.toBeInTheDocument()
    })

    it('copies Studio details without a version, system or crash number', async () => {
      const writeText = vi.fn().mockResolvedValue(undefined)
      Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true })
      render(
        <MemoryRouter initialEntries={[routePaths.runs]}>
          <ReportProblem appearance="button" />
        </MemoryRouter>,
      )
      await chooseFrom(screen.getByRole('button', { name: 'Report a problem' }), /Copy details/)
      await waitFor(() => expect(writeText).toHaveBeenCalledOnce())
      expect(writeText.mock.calls[0][0]).toBe(
        ['Graphrt problem report', 'Product: Graphrt Studio', 'Page: /runs', '', 'Report form: https://console.graphrt.com/report#produk=studio&layar=%2Fruns', 'Email: hello@graphrt.com'].join('\n'),
      )
    })
  })
})

describe('the failed run of the sample', () => {
  beforeEach(() => {
    resetSampleProblemReports()
    resetSampleProblems()
  })

  it('keeps the run id of the address out of the link', async () => {
    render(
      <MemoryRouter initialEntries={[`${routePaths.errorStates}?runId=${sampleFailedRunId}`]}>
        <ErrorStatesPage />
      </MemoryRouter>,
    )
    await screen.findByRole('heading', { level: 1, name: 'Could not read your email' })
    await chooseFrom(screen.getAllByRole('button', { name: 'Report a problem' })[0], /Open the report form/)
    expect(lastLink()).not.toContain(sampleFailedRunId)
  })
})
