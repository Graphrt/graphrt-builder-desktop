import { act, fireEvent, render, screen } from '@testing-library/react'
import { useState } from 'react'
import type { WatchSupport } from '@/api/browserRecorderTypes'
import type { FlowSummary } from '@/api/types'
import { WatchChoice, opensBrowserPage, useWatchChoice } from './WatchChoice'

/** The test form's "Watch it in a browser window": offered only for an agent that opens a page, with a plugin that can. */

let support: WatchSupport = 'ready'
let asked = 0

vi.mock('@/api/browserRecorder', () => ({
  getBrowserWatchSupport: async () => {
    asked += 1
    return support
  },
}))

function summary(...nodeTypes: string[]): FlowSummary {
  return {
    steps: nodeTypes.map((nodeType, index) => ({ id: `s${index}`, nodeType, title: nodeType, detail: '', needsApproval: false, depth: 0 })),
    inputs: [],
    modelProviders: [],
    env: [],
  }
}

function Probe({ flow }: { flow: FlowSummary | null }) {
  const choice = useWatchChoice(flow)
  const [, rerender] = useState(0)
  return (
    <div>
      <WatchChoice support={choice.support} watch={choice.watch} onChange={(watch) => { choice.setWatch(watch); rerender((n) => n + 1) }} disabled={false} />
      <output aria-label="result">{`${choice.support}:${choice.watch}`}</output>
    </div>
  )
}

async function renderProbe(flow: FlowSummary | null) {
  const rendered = render(<Probe flow={flow} />)
  await act(async () => {})
  return rendered
}

beforeEach(() => {
  support = 'ready'
  asked = 0
})

describe('opensBrowserPage', () => {
  it('is true only for a workflow with a browser-automation open step', () => {
    expect(opensBrowserPage(summary('start', 'browser-automation.open', 'answer'))).toBe(true)
    expect(opensBrowserPage(summary('start', 'browser-automation.click'))).toBe(false)
    expect(opensBrowserPage(null)).toBe(false)
  })
})

describe('Watch choice', () => {
  it('is on by default for an agent that opens a page and the plugin can show it', async () => {
    await renderProbe(summary('browser-automation.open'))

    expect(screen.getByRole('checkbox', { name: /Watch it in a browser window/ })).toBeChecked()
    expect(screen.getByLabelText('result')).toHaveTextContent('ready:true')
    fireEvent.click(screen.getByRole('checkbox', { name: /Watch it in a browser window/ }))
    expect(screen.getByLabelText('result')).toHaveTextContent('ready:false')
  })

  it('shows nothing, and asks nothing, for an agent that opens no browser page', async () => {
    await renderProbe(summary('answer'))

    expect(screen.queryByRole('checkbox')).not.toBeInTheDocument()
    expect(screen.getByLabelText('result')).toHaveTextContent('unavailable:false')
    expect(asked).toBe(0)
  })

  it('says to update an old plugin and never asks to watch', async () => {
    support = 'needs_update'
    await renderProbe(summary('browser-automation.open'))

    expect(screen.queryByRole('checkbox')).not.toBeInTheDocument()
    expect(screen.getByText(/update the Browser automation plugin/)).toBeInTheDocument()
    expect(screen.getByLabelText('result')).toHaveTextContent('needs_update:false')
  })

  it('shows nothing where the app cannot show a window', async () => {
    support = 'unavailable'
    await renderProbe(summary('browser-automation.open'))

    expect(screen.queryByRole('checkbox')).not.toBeInTheDocument()
  })
})
