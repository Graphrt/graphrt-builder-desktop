import { fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import type { CommandHandlers } from '@/test/desktopBackend'
import { CrashReportNotice } from '@/pages/crash-reports/CrashReportNotice'
import { routePaths } from '@/routes'
import { ReportProblem } from './ReportProblem'

/**
 * In the desktop app the window sends the backend only the screen's pattern and, after a crash, the
 * crash report's id: the link itself is built and checked in Rust (`open_problem_report`).
 */

const fakeBackend = vi.hoisted(() => ({ handlers: {} as CommandHandlers }))
vi.mock('@/api/client', async (importOriginal) => {
  const { createDesktopClient } = await import('@/test/desktopBackend')
  return createDesktopClient(await importOriginal(), fakeBackend)
})

const crashReportId = '20261226T081500123Z-0a1b2c3d'

function recordCalls(): Array<{ command: string; args: Record<string, unknown> }> {
  const calls: Array<{ command: string; args: Record<string, unknown> }> = []
  fakeBackend.handlers = {
    get_crash_notice: () => ({ report: { id: crashReportId, kind: 'panic', createdAt: '2026-12-26T08:15:00Z', message: 'index out of bounds in /home/budi' }, offersSharing: true }),
    open_problem_report: (args) => {
      calls.push({ command: 'open_problem_report', args })
      return null
    },
    open_crash_report_issue: (args) => {
      calls.push({ command: 'open_crash_report_issue', args })
      return null
    },
  }
  return calls
}

async function choose(button: HTMLElement, choice: RegExp) {
  fireEvent.click(button)
  fireEvent.click(within(await screen.findByRole('menu')).getByRole('menuitem', { name: choice }))
}

describe('Report a problem in the desktop app', () => {
  it('asks the backend for the form with the screen and the language', async () => {
    const calls = recordCalls()
    render(
      <MemoryRouter initialEntries={['/agents/invoice-for-pt-maju-jaya/steps?ask=secret']}>
        <ReportProblem appearance="button" />
      </MemoryRouter>,
    )
    await choose(screen.getByRole('button', { name: 'Report a problem' }), /Open the report form/)
    await waitFor(() => expect(calls).toHaveLength(1))
    expect(calls[0]).toEqual({ command: 'open_problem_report', args: { context: { screen: '/agents/:agentId/steps' }, channel: 'form', language: 'en' } })
  })

  it('names the crash in the notice after a crash and keeps its own GitHub issue as the second choice', async () => {
    const calls = recordCalls()
    render(
      <MemoryRouter initialEntries={[routePaths.home]}>
        <CrashReportNotice />
      </MemoryRouter>,
    )
    const notice = await screen.findByRole('status', { name: 'Crash report notice' })
    const buttons = within(notice).getAllByRole('button').map((button) => button.textContent)
    expect(buttons.indexOf('Report a problem')).toBeLessThan(buttons.indexOf('Open a GitHub issue'))

    await choose(within(notice).getByRole('button', { name: 'Report a problem' }), /Open the report form/)
    await waitFor(() => expect(calls).toHaveLength(1))
    expect(calls[0]).toEqual({ command: 'open_problem_report', args: { context: { screen: '/home', crashReportId }, channel: 'form', language: 'en' } })

    fireEvent.click(within(notice).getByRole('button', { name: 'Report a problem' }))
    expect(within(await screen.findByRole('menu')).queryByText(/Everyone can read GitHub issues/)).not.toBeInTheDocument()
  })

  it('shows why the link could not be opened', async () => {
    recordCalls()
    fakeBackend.handlers.open_problem_report = () => {
      throw new Error('could not open the browser: xdg-open not found')
    }
    render(
      <MemoryRouter initialEntries={[routePaths.home]}>
        <ReportProblem appearance="button" />
      </MemoryRouter>,
    )
    await choose(screen.getByRole('button', { name: 'Report a problem' }), /Send by email/)
    expect(await screen.findByRole('alert')).toHaveTextContent('Could not open it: could not open the browser: xdg-open not found')
  })
})
