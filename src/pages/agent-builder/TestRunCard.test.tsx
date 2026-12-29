import { fireEvent, render, screen, within } from '@testing-library/react'
import type { TestRunReport } from '@/api/testRunTypes'
import { TestRunCard } from './TestRunCard'
import type { TestRunState } from './useTestRun'

const passed: TestRunReport = {
  mode: 'fixture',
  status: 'passed',
  inputSource: 'WhatsApp',
  output: [{ name: 'reminder', text: 'Hi Contoh Nama, your invoice is due.' }],
  steps: [
    { id: 'write', title: 'Write the reminder', state: 'fixture' },
    { id: 'send', title: 'Send WhatsApp', state: 'dry_run' },
  ],
  wouldSend: [{ stepId: 'send', title: 'Send WhatsApp', preview: 'to: +6281234567890\ntext: Hi Contoh Nama' }],
  fixAttempts: 0,
  fixes: [],
  modelCalls: { agent: 0, builder: 0 },
  agentVersion: 1,
}

function renderCard(state: TestRunState, handlers: Partial<Parameters<typeof TestRunCard>[0]> = {}) {
  const props = { onContinue: vi.fn(), onFixInChat: vi.fn(), onRun: vi.fn(), ...handlers }
  render(<TestRunCard state={state} {...props} />)
  return props
}

describe('TestRunCard', () => {
  it('shows nothing before a test starts', () => {
    const { container } = render(<TestRunCard state={{ phase: 'idle' }} onContinue={vi.fn()} onFixInChat={vi.fn()} onRun={vi.fn()} />)
    expect(container).toBeEmptyDOMElement()
  })

  it('says what it is trying while it runs, and offers no action yet', () => {
    renderCard({ phase: 'running', mode: 'fixture', progress: null })
    expect(screen.getByText('Trying your agent on sample data…')).toBeInTheDocument()
    expect(screen.queryByRole('button')).not.toBeInTheDocument()
  })

  it('shows the result, what it would send (not sent) and the model calls', () => {
    renderCard({ phase: 'done', report: passed })
    const card = screen.getByRole('region', { name: 'Test run' })
    expect(within(card).getByText(/like WhatsApp would give it\. No model was called and nothing was sent/)).toBeInTheDocument()
    expect(within(card).getByText('It worked')).toBeInTheDocument()
    expect(within(card).getByText('Hi Contoh Nama, your invoice is due.')).toBeInTheDocument()
    const wouldSend = within(card).getByRole('region', { name: 'What it would send' })
    expect(within(wouldSend).getByText('Not sent')).toBeInTheDocument()
    expect(within(wouldSend).getByText(/to: \+6281234567890/)).toBeInTheDocument()
    expect(within(card).getByText('Model calls: 0 by the agent, 0 by the builder')).toBeInTheDocument()
    expect(within(card).getByText('Steps it ran (2)')).toBeInTheDocument()
  })

  it('continues to the test screen, prefills the chat to fix it and runs with real data', () => {
    const handlers = renderCard({ phase: 'done', report: passed })
    fireEvent.click(screen.getByRole('button', { name: 'Continue to try it' }))
    expect(handlers.onContinue).toHaveBeenCalledTimes(1)
    fireEvent.click(screen.getByRole('button', { name: 'Fix it in chat' }))
    expect(handlers.onFixInChat).toHaveBeenCalledWith('The test run result is not what I wanted: ')
    fireEvent.click(screen.getByRole('button', { name: 'Run with real data' }))
    expect(handlers.onRun).toHaveBeenCalledWith('real')
  })

  it('after a real run offers the sample data again instead', () => {
    const handlers = renderCard({ phase: 'done', report: { ...passed, mode: 'real', modelCalls: { agent: 2, builder: 0 } } })
    expect(screen.getByText(/I ran your agent once on real data with its real model\. No email or message was sent/)).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Run with real data' })).not.toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'Run on sample data' }))
    expect(handlers.onRun).toHaveBeenCalledWith('fixture')
  })

  it('shows a failure as it is after two fixes and puts it in the chat request', () => {
    const failed: TestRunReport = {
      ...passed,
      status: 'failed',
      error: 'The step "Write the reminder" failed: boom',
      output: [],
      wouldSend: [],
      fixAttempts: 2,
      fixes: ['Changed 1 step', 'Changed 2 steps'],
      modelCalls: { agent: 0, builder: 2 },
      steps: [{ id: 'write', title: 'Write the reminder', state: 'failed', note: 'boom' }],
    }
    const handlers = renderCard({ phase: 'done', report: failed })
    expect(screen.getByText('It did not work')).toBeInTheDocument()
    expect(screen.getByRole('alert')).toHaveTextContent('The step "Write the reminder" failed: boom')
    expect(screen.getByText('I fixed problems 2 times and tested again.')).toBeInTheDocument()
    expect(screen.getByText('It still fails after two fixes, so this is the result as it is.')).toBeInTheDocument()
    expect(screen.getByText('It made no result.')).toBeInTheDocument()
    expect(screen.getByText('Model calls: 0 by the agent, 2 by the builder')).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'Fix it in chat' }))
    expect(handlers.onFixInChat).toHaveBeenCalledWith('The test run showed a problem. The step "Write the reminder" failed: boom Can you fix it?')
  })

  it('explains a test that could not start and lets the person try again', () => {
    const handlers = renderCard({ phase: 'done', report: { ...passed, status: 'not_run', error: 'whatsapp-api is not installed yet', output: [], wouldSend: [], steps: [] } })
    expect(screen.getByRole('alert')).toHaveTextContent('The test could not run: whatsapp-api is not installed yet')
    expect(screen.queryByText('What it made')).not.toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'Continue to try it' }))
    expect(handlers.onContinue).toHaveBeenCalled()
  })

  it('reports a call that failed and can run again', () => {
    const handlers = renderCard({ phase: 'error', mode: 'fixture', message: 'no connection' })
    expect(screen.getByRole('alert')).toHaveTextContent('The test could not run: no connection')
    fireEvent.click(screen.getByRole('button', { name: 'Run on sample data' }))
    expect(handlers.onRun).toHaveBeenCalledWith('fixture')
  })
})
