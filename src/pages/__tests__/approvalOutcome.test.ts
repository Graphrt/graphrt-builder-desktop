import { readPendingApprovals } from '@/api/pauseReasons'
import type { PendingApproval } from '@/api/runReviewTypes'
import type { Run } from '@/api/types'
import { buildApprovalAnswer, collectAnswersByResumeKey } from '@/pages/agent-run/approvalForm'

/** What an approval step's button means is copied into the answer from the step's definition, never guessed. */

function pausedRun(actions: unknown[]): Run {
  return {
    id: 'run-1',
    agentId: 'outreach',
    agentVersion: 1,
    trigger: 'manual',
    status: 'paused',
    startedAt: '2026-12-08T08:00:00Z',
    finishedAt: null,
    outputs: null,
    errorMessage: null,
    errorType: null,
    pauseReasons: [{ frame: '', node_id: 'decide', kind: 'human_input', data: { prompt: 'Send it?', fields: [], actions } }],
  }
}

function firstApproval(actions: unknown[]): PendingApproval {
  const [approval] = readPendingApprovals(pausedRun(actions))
  if (!approval) throw new Error('the run has no question')
  return approval
}

describe('the outcome of an approval step button', () => {
  const declared = [
    { id: 'send', title: 'Send', outcome: 'approve' },
    { id: 'hold', title: 'Hold', outcome: 'reject' },
    { id: 'later', title: 'Ask me later' },
  ]

  it('is read from the pause data and sent with the answer to the pressed button', () => {
    const approval = firstApproval(declared)
    expect(approval.actions.map((action) => action.outcome)).toEqual(['approve', 'reject', undefined])
    expect(buildApprovalAnswer(approval, 'send', {})).toEqual({ action: 'send', values: {}, outcome: 'approve' })
    expect(buildApprovalAnswer(approval, 'hold', {})).toEqual({ action: 'hold', values: {}, outcome: 'reject' })
  })

  it('is left out for a button the workflow says nothing about', () => {
    const answer = buildApprovalAnswer(firstApproval(declared), 'later', {})
    expect(answer).toEqual({ action: 'later', values: {} })
    expect('outcome' in answer).toBe(false)
  })

  it('is never taken from the id or title of a button', () => {
    const approval = firstApproval([{ id: 'approve', title: 'Approve' }, { id: 'reject', title: 'Reject' }])
    expect(approval.actions.every((action) => action.outcome === undefined)).toBe(true)
    expect(buildApprovalAnswer(approval, 'approve', {})).toEqual({ action: 'approve', values: {} })
  })

  it('ignores a word that is not approve or reject, and an id the step does not have', () => {
    const approval = firstApproval([{ id: 'maybe', title: 'Maybe', outcome: 'yes' }, { id: 'odd', outcome: 7 }])
    expect(approval.actions.map((action) => action.outcome)).toEqual([undefined, undefined])
    expect(buildApprovalAnswer(firstApproval(declared), 'missing', {})).toEqual({ action: 'missing', values: {} })
  })

  it('stays in the answer of the step when answers are gathered for resume_run', () => {
    const approval = firstApproval(declared)
    const answer = buildApprovalAnswer(approval, 'send', {})
    expect(collectAnswersByResumeKey([[approval, answer]])).toEqual({ decide: { action: 'send', values: {}, outcome: 'approve' } })
  })

  it('does not touch the Allow / Decline answer of a tool call', () => {
    const toolRun: Run = {
      ...pausedRun([]),
      pauseReasons: [{ frame: '', node_id: 'agent_step', kind: 'tool_approval', data: { calls: [{ id: 'c1', name: 'send_message', arguments: {} }] } }],
    }
    const [call] = readPendingApprovals(toolRun)
    expect(buildApprovalAnswer(call, 'allow', {})).toEqual({ approvals: { c1: true } })
    expect(buildApprovalAnswer(call, 'decline', {})).toEqual({ approvals: { c1: false } })
  })
})
