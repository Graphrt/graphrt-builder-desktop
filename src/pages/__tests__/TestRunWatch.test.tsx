import { fireEvent, render, screen } from '@testing-library/react'
import { MemoryRouter, Route, Routes } from 'react-router-dom'
import * as runsApi from '@/api/runs'
import { sampleBuilderBackend } from '@/api/sampleBackend/builder'
import { resetSamplePlugins } from '@/api/sampleBackend/plugins'
import { resetSampleRuns, sampleRunsBackend } from '@/api/sampleBackend/runs'
import type { FlowSummary } from '@/api/types'
import { routePaths } from '@/routes'
import { TestRunPage } from '@/pages/TestRunPage'
import { flushBackendCalls } from '@/test/runTestUtils'

/** A test of an agent that opens a browser page can be watched: the form's choice reaches `start_run`. */

vi.mock('@/api/browserRecorder', () => ({ getBrowserWatchSupport: async () => 'ready' }))
vi.mock('@/api/runs', async (importOriginal) => {
  const original = await importOriginal<typeof import('@/api/runs')>()
  return { ...original, startRun: vi.fn(original.startRun) }
})

function flow(nodeTypes: string[]): FlowSummary {
  return {
    steps: nodeTypes.map((nodeType, index) => ({ id: `s${index}`, nodeType, title: nodeType, detail: '', needsApproval: false, depth: 0 })),
    inputs: [],
    modelProviders: [],
    env: [],
  }
}

function renderPage() {
  return render(
    <MemoryRouter initialEntries={[routePaths.testRun]}>
      <Routes>
        <Route path={routePaths.testRun} element={<TestRunPage />} />
      </Routes>
    </MemoryRouter>,
  )
}

describe('TestRunPage watching a browser test', () => {
  beforeEach(() => {
    vi.useFakeTimers()
    resetSampleRuns()
    resetSamplePlugins()
    vi.mocked(runsApi.startRun).mockClear()
    vi.spyOn(sampleRunsBackend, 'getLastRunInputs').mockResolvedValue(null)
  })

  afterEach(() => {
    vi.restoreAllMocks()
    vi.useRealTimers()
  })

  it('starts the test with a visible window when the agent opens a page and the box is left on', async () => {
    vi.spyOn(sampleBuilderBackend, 'getFlowSummary').mockResolvedValue(flow(['start', 'browser-automation.open', 'browser-automation.click']))
    renderPage()
    await flushBackendCalls()

    expect(screen.getByRole('checkbox', { name: /Watch it in a browser window/ })).toBeChecked()
    fireEvent.click(screen.getByRole('button', { name: 'Start the test' }))
    await flushBackendCalls()

    expect(runsApi.startRun).toHaveBeenCalledWith(expect.any(String), 'test', {}, { watch: true })
  })

  it('starts a hidden test when the person unchecks the box', async () => {
    vi.spyOn(sampleBuilderBackend, 'getFlowSummary').mockResolvedValue(flow(['browser-automation.open']))
    renderPage()
    await flushBackendCalls()

    fireEvent.click(screen.getByRole('checkbox', { name: /Watch it in a browser window/ }))
    fireEvent.click(screen.getByRole('button', { name: 'Start the test' }))
    await flushBackendCalls()

    expect(runsApi.startRun).toHaveBeenCalledWith(expect.any(String), 'test', {}, { watch: false })
  })

  it('offers no choice for an agent that opens no browser page', async () => {
    vi.spyOn(sampleBuilderBackend, 'getFlowSummary').mockResolvedValue(flow(['start', 'answer']))
    renderPage()
    await flushBackendCalls()

    expect(screen.queryByRole('checkbox', { name: /Watch it in a browser window/ })).not.toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'Start the test' }))
    await flushBackendCalls()
    expect(runsApi.startRun).toHaveBeenCalledWith(expect.any(String), 'test', {}, { watch: false })
  })
})
