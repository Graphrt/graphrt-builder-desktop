import { fireEvent, render, screen, within } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { readPendingApprovals } from '@/api/pauseReasons'
import type { PendingApproval } from '@/api/runReviewTypes'
import type { Run } from '@/api/types'
import { ApprovalCard } from '@/pages/agent-run/ApprovalCard'
import { describeDeadline, describeTimeLeft, humanizeArgumentName, toolArgumentRows } from '@/pages/agent-run/approvalDisplay'
import { buildApprovalAnswer, collectAnswersByResumeKey } from '@/pages/agent-run/approvalForm'
import { readPauseDeadline, readPauseQuestion } from '@/pages/agent-run/runPauseQuestion'

/** Approval cards for agent tool calls and for approval steps with a time limit. */

function buildPausedRun(pauseReasons: Run['pauseReasons']): Run {
  return {
    id: 'run-1',
    agentId: 'leads',
    agentVersion: 1,
    trigger: 'test',
    status: 'paused',
    startedAt: '2026-11-21T08:00:00Z',
    finishedAt: null,
    outputs: null,
    errorMessage: null,
    errorType: null,
    pauseReasons,
  }
}

const toolApprovalRun = buildPausedRun([
  {
    frame: '',
    node_id: 'find_leads',
    kind: 'tool_approval',
    data: {
      calls: [
        { id: 'c1', name: 'send_message', provider: 'whatsapp-web', tool: 'send_message', arguments: { phone: '+62 812', text: 'Halo!', api_key: 'abc' } },
        { id: 'c2', name: 'send_file', arguments: { path: '/tmp/menu.pdf', headers: { Authorization: 'Bearer zzz' } } },
      ],
    },
  },
])

function readFirstApproval(run: Run): PendingApproval {
  const [approval] = readPendingApprovals(run)
  if (!approval) throw new Error('expected a pending approval')
  return approval
}

describe('tool call approvals', () => {
  it('reads one Allow / Decline question per tool call, with secrets hidden', () => {
    const approvals = readPendingApprovals(toolApprovalRun)
    expect(approvals.map((approval) => approval.id)).toEqual(['find_leads#c1', 'find_leads#c2'])
    expect(approvals.every((approval) => approval.kind === 'toolCall' && approval.resumeKey === 'find_leads')).toBe(true)
    expect(approvals[0].toolCall).toMatchObject({ callId: 'c1', provider: 'whatsapp-web', tool: 'send_message', arguments: { phone: '+62 812', text: 'Halo!', api_key: '[hidden]' } })
    expect(approvals[1].toolCall?.arguments).toEqual({ path: '/tmp/menu.pdf', headers: { Authorization: '[hidden]' } })
    expect(approvals[0].actions.map((action) => action.title)).toEqual(['Allow', 'Decline'])
    expect(readPauseQuestion(toolApprovalRun)).toBe('Wants to use 2 tools')
  })

  it('answers each call by id and merges the answers of one agent step', () => {
    const [first, second] = readPendingApprovals(toolApprovalRun)
    const firstAnswer = buildApprovalAnswer(first, 'allow', {})
    const secondAnswer = buildApprovalAnswer(second, 'decline', {})
    expect(firstAnswer).toEqual({ approvals: { c1: true } })
    expect(collectAnswersByResumeKey([[first, firstAnswer], [second, secondAnswer]])).toEqual({ find_leads: { approvals: { c1: true, c2: false } } })
  })

  it('shows the tool and its arguments as JSON and answers Allow or Decline', () => {
    const onAnswer = vi.fn()
    const approval = readFirstApproval(toolApprovalRun)
    render(<ApprovalCard approval={{ ...approval, stepTitle: 'Find and contact leads' }} onAnswer={onAnswer} />)

    expect(screen.getByRole('heading', { name: 'Allow send_message?' })).toBeInTheDocument()
    expect(screen.getByText('Find and contact leads wants to use this tool')).toBeInTheDocument()
    expect(screen.getByText('whatsapp-web › send_message')).toBeInTheDocument()
    const argumentsBlock = screen.getByLabelText('Tool arguments')
    expect(argumentsBlock).toHaveTextContent('"phone": "+62 812"')
    expect(argumentsBlock).toHaveTextContent('"api_key": "[hidden]"')
    expect(argumentsBlock).not.toHaveTextContent('abc')

    fireEvent.click(screen.getByRole('button', { name: 'Allow' }))
    fireEvent.click(screen.getByRole('button', { name: 'Decline' }))
    expect(onAnswer.mock.calls).toEqual([[{ approvals: { c1: true } }], [{ approvals: { c1: false } }]])
  })

  it("shows the agent's reason when the pause carries one", () => {
    const approval = readFirstApproval(
      buildPausedRun([{ frame: '', node_id: 'agent', kind: 'tool_approval', data: { calls: [{ id: 'c9', name: 'search', reason: 'To find cafes nearby', arguments: {} }] } }]),
    )
    render(<ApprovalCard approval={approval} onAnswer={vi.fn()} />)
    expect(screen.getByText('To find cafes nearby')).toBeInTheDocument()
    expect(screen.getByText('search')).toBeInTheDocument()
  })
})

describe('approval deadlines', () => {
  const now = Date.parse('2026-11-21T10:00:00Z')

  it('describes the time left', () => {
    expect(describeTimeLeft('2026-11-21T12:00:00Z', now)).toBe('Expires in 2h')
    expect(describeTimeLeft('2026-11-21T11:30:00Z', now)).toBe('Expires in 1h 30m')
    expect(describeTimeLeft('2026-11-21T10:45:00Z', now)).toBe('Expires in 45 min')
    expect(describeTimeLeft('2026-11-24T10:00:00Z', now)).toBe('Expires in 3d')
    expect(describeTimeLeft('2026-11-21T09:00:00Z', now)).toBe('Expiring now')
    expect(describeTimeLeft(null, now)).toBeNull()
  })

  it('shows the countdown and the timeout outcome on the card', () => {
    vi.useFakeTimers({ toFake: ['Date'] })
    vi.setSystemTime(now)
    try {
      const timedRun = buildPausedRun([
        {
          frame: '',
          node_id: 'ask',
          kind: 'human_input',
          expires_at: '2026-11-21T12:00:00Z',
          on_timeout: { kind: 'answer', action: 'skip' },
          data: { prompt: 'Send this message?', fields: [], actions: [{ id: 'send', title: 'Send' }, { id: 'skip', title: 'Skip' }], timeout_ms: null },
        },
      ])
      const approval = readFirstApproval(timedRun)
      expect(approval.onTimeout).toEqual({ kind: 'answer', action: 'skip' })
      render(<ApprovalCard approval={approval} onAnswer={vi.fn()} />)
      expect(screen.getByText('Expires in 2h, then Skip')).toBeInTheDocument()
      expect(readPauseDeadline(timedRun, now)).toBe('Expires in 2h')
    } finally {
      vi.useRealTimers()
    }
  })

  it('says the run stops when the step has no timeout button', () => {
    const approval = readFirstApproval(
      buildPausedRun([{ frame: '', node_id: 'ask', kind: 'human_input', expires_at: '2026-11-21T10:20:00Z', on_timeout: { kind: 'stop' }, data: { prompt: 'Go?' } }]),
    )
    expect(describeDeadline(approval, now)).toBe('Expires in 20 min, then the run stops')
    const forever = readFirstApproval(buildPausedRun([{ frame: '', node_id: 'ask', kind: 'human_input', data: { prompt: 'Go?' } }]))
    expect(describeDeadline(forever, now)).toBeNull()
  })
})

describe('approval steps with an Adaptive Card', () => {
  const card = {
    $ui: 'adaptive_card',
    version: 1,
    card: {
      type: 'AdaptiveCard',
      version: '1.5',
      body: [
        { type: 'TextBlock', text: 'Refund **Rp 250.000** to Sari?', wrap: true },
        { type: 'Input.Text', id: 'note', label: 'Note to customer' },
      ],
      actions: [
        { type: 'Action.Submit', id: 'approve', title: 'Approve refund' },
        { type: 'Action.Submit', id: 'reject', title: 'Reject' },
      ],
    },
  }
  const cardRun = buildPausedRun([
    { frame: '', node_id: 'ask', kind: 'human_input', data: { prompt: 'Approve the refund?', fields: [], actions: [{ id: 'approve', title: 'Approve' }, { id: 'reject', title: 'Reject' }], card } },
  ])

  it('reads the card of the pause and ignores anything that is not a block', () => {
    expect(readFirstApproval(cardRun).card).toEqual(card)
    const notABlock = buildPausedRun([{ frame: '', node_id: 'ask', kind: 'human_input', data: { card: { html: '<b>x</b>' } } }])
    expect(readFirstApproval(notABlock).card).toBeNull()
  })

  it('answers with the card button and its inputs instead of the plain buttons', async () => {
    const onAnswer = vi.fn()
    render(<ApprovalCard approval={readFirstApproval(cardRun)} onAnswer={onAnswer} />)
    fireEvent.change(await screen.findByLabelText('Note to customer'), { target: { value: 'Sorry' } })
    expect(screen.queryByRole('button', { name: 'Approve' })).not.toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'Approve refund' }))
    expect(onAnswer).toHaveBeenCalledWith({ action: 'approve', values: { note: 'Sorry' } })
  })

  it('says what a tool that pays would pay, with whom, and that it cannot be taken back', () => {
    const onAnswer = vi.fn()
    const approval = readFirstApproval(
      buildPausedRun([
        {
          frame: '',
          node_id: 'billing',
          kind: 'tool_approval',
          data: { calls: [{ id: 'p1', name: 'create_invoice', provider: 'xendit', tool: 'create_invoice', effects: ['write', 'pay'], arguments: { payer_email: 'budi@example.com', amount: 150000, description: 'Catering 20 pax' } }] },
        },
      ]),
    )
    render(
      <MemoryRouter>
        <ApprovalCard approval={approval} onAnswer={onAnswer} />
      </MemoryRouter>,
    )

    expect(screen.getByRole('heading', { name: 'Let the agent pay with Xendit?' })).toBeInTheDocument()
    expect(screen.getByText('Moves money')).toBeInTheDocument()
    const paid = screen.getByLabelText('What will be paid')
    expect(within(paid).getByText('Payer email')).toBeInTheDocument()
    expect(within(paid).getByText('budi@example.com')).toBeInTheDocument()
    expect(within(paid).getByText('150,000')).toBeInTheDocument()
    expect(within(paid).getByText('Catering 20 pax')).toBeInTheDocument()
    expect(screen.getByText('A payment cannot be taken back. Check the amount and who receives it.')).toBeInTheDocument()
    expect(screen.getByRole('link', { name: 'Let this tool run without asking (Xendit settings)' })).toHaveAttribute('href', '/plugins/xendit?section=settings')

    fireEvent.click(screen.getByRole('button', { name: 'Decline' }))
    expect(onAnswer).toHaveBeenCalledWith({ approvals: { p1: false } })
  })

  it('says a tool that sends would send, and offers no plugin link for another agent', () => {
    const approval = readFirstApproval(
      buildPausedRun([
        { frame: '', node_id: 'reply', kind: 'tool_approval', data: { calls: [{ id: 's1', name: 'send_message', provider: 'telegram-bot', tool: 'send_message', effects: ['send'], arguments: { chat_id: 42, text: 'Halo!\nPesanan siap.' } }] } },
      ]),
    )
    render(<ApprovalCard approval={approval} onAnswer={vi.fn()} />)
    expect(screen.getByRole('heading', { name: 'Let the agent send with Telegram Bot?' })).toBeInTheDocument()
    expect(within(screen.getByLabelText('What will be sent')).getByText(/Pesanan siap/)).toBeInTheDocument()
    // Without the app's router (the live test run's card in a dialog) there is no link to follow.
    expect(screen.queryByRole('link')).not.toBeInTheDocument()

    const agentCall = readFirstApproval(buildPausedRun([{ frame: '', node_id: 'lead', kind: 'tool_approval', data: { calls: [{ id: 'a1', name: 'helper', provider: 'agents', tool: 'helper', arguments: {} }] } }]))
    expect(screen.queryAllByRole('heading', { name: /Let the agent/ }).length).toBe(1)
    render(<ApprovalCard approval={agentCall} onAnswer={vi.fn()} />)
    expect(screen.getByRole('heading', { name: 'Allow helper?' })).toBeInTheDocument()
    expect(screen.getByText('Nothing else')).toBeInTheDocument()
  })

  it('reads argument names as words', () => {
    expect(humanizeArgumentName('chat_id')).toBe('Chat id')
    expect(humanizeArgumentName('payerEmail')).toBe('Payer email')
    expect(toolArgumentRows({ chat_id: 52811094, userId: 1234567, amount: 1500000 }).map((row) => row.value)).toEqual(['52811094', '1234567', '1,500,000'])
    expect(toolArgumentRows({ to: '+62 812', items: [1, 2] })).toEqual([
      { name: 'to', label: 'To', value: '+62 812' },
      { name: 'items', label: 'Items', value: '[1,2]' },
    ])
    expect(toolArgumentRows('plain text')).toEqual([])
  })
})
