import { applyDeployEvent, currentDeployStep, deployProgressPercent, deployStepViews, describeCliNeed, describeDeployFailure, describeDeploymentStatus, describeTimeAgo, failedDeployStep, plainErrorMessage } from '../deployDisplay'
import { describeOnlineError, mergeRunsByPlace, toOnlineRunRecord, toPlaceFilter } from '@/pages/runs/onlineRuns'

describe('deploy progress', () => {
  it('moves the bar per step and names the running one', () => {
    let states = {}
    expect(deployProgressPercent(states)).toBe(0)
    states = applyDeployEvent(states, { kind: 'step', agentId: 'a', step: 'preparing', status: 'done', message: null })
    states = applyDeployEvent(states, { kind: 'step', agentId: 'a', step: 'secrets', status: 'running', message: null })
    states = applyDeployEvent(states, { kind: 'log', agentId: 'a', line: 'ignored' })
    expect(deployProgressPercent(states)).toBe(38)
    expect(currentDeployStep(states)).toBe('secrets')
  })
})

describe('plain words', () => {
  it('describes statuses, the tools and times without technical terms', () => {
    expect(describeDeploymentStatus('needs_attention').label).toBe('needs attention')
    expect(describeCliNeed({ status: 'not_installed', version: '0.9.0', downloadSizeBytes: 9_400_000, onlineFeatures: false })).toContain('download ~9 MB')
    expect(describeCliNeed({ status: 'not_available', version: null, downloadSizeBytes: null, onlineFeatures: false })).toMatch(/not available yet.*graphrt deploy --direct.*server image/)
    const now = new Date('2026-11-24T12:00:00Z')
    expect(describeTimeAgo('2026-11-24T10:00:00Z', now)).toBe('2 hours ago')
    expect(describeTimeAgo(null, now)).toBe('not yet')
    expect(plainErrorMessage(new Error('invalid input: paste your key'))).toBe('Paste your key')
  })
})

describe('online runs', () => {
  const onlineRun = { agentId: 'a1', sourceName: 'Menu chatbot', place: 'Fly.io', run: { id: 'r1', workflow: 'menu', status: 'failed', startedAt: '2026-11-24T09:12:00Z', finishedAt: '2026-11-24T09:12:05Z', error: 'The AI service was busy', errorType: null } }

  it('maps a cloud run to an Online row', () => {
    const record = toOnlineRunRecord(onlineRun, new Date('2026-11-24T12:00:00Z'))
    expect(record).toMatchObject({ place: 'online', status: 'failed', result: 'The AI service was busy', agentName: 'Menu chatbot' })
    expect(record.timing).toContain('ran online on Fly.io')
  })

  it('says in plain words when a run stopped at its spending limit', () => {
    expect(describeOnlineError({ error: 'token budget of 1000 exceeded (2229 used)', errorType: 'limit_exceeded' })).toBe('Stopped at its token limit per run: 2,229 tokens used of 1,000')
    expect(describeOnlineError({ error: 'cost budget of 1000 micro units exceeded (1689 used)', errorType: 'limit_exceeded' })).toBe('Stopped at its money limit per run: about $0.0017 used of $0.001')
    // Other limits and other errors stay as the server said them.
    expect(describeOnlineError({ error: 'step limit of 50 exceeded', errorType: 'limit_exceeded' })).toBe('step limit of 50 exceeded')
    // graphrt 0.6.5: stopped before a call the rest of the budget cannot pay for.
    expect(describeOnlineError({ error: "the run's budget does not afford another call to `openai/gpt-4o-mini`: its input is about 2907 tokens, and what is left buys 0 output tokens (16 needed)", errorType: 'limit_exceeded' })).toBe('Stopped at its spending limit per run: what was left could not pay for its next answer')
    expect(describeOnlineError({ error: 'token budget of 1000 exceeded (2229 used)', errorType: null })).toBe('token budget of 1000 exceeded (2229 used)')
    expect(describeOnlineError({ error: null, errorType: null })).toBeNull()
    // A server that does not give the agent file a setting it reads (graphrt#194).
    expect(describeOnlineError({ error: 'the workflow needs env `SHOP_TOKEN`, which the host does not give it (SHOP_TOKEN, SHOP_REGION): the server gives a bundle env with --bundle-env SHOP_TOKEN', errorType: 'env_refused' })).toBe("Didn't start: the server doesn't give it SHOP_TOKEN, SHOP_REGION. Ask your IT team to add it to GRAPHRT_BUNDLE_ENV.")
    const stopped = toOnlineRunRecord({ ...onlineRun, run: { ...onlineRun.run, error: 'cost budget of 1000 micro units exceeded (1689 used)', errorType: 'limit_exceeded' } })
    expect(stopped.result).toBe('Stopped at its money limit per run: about $0.0017 used of $0.001')
  })

  it('filters by place and merges newest first', () => {
    const local = { id: 'l', agentName: 'x', startedBy: 'You', when: '', result: '', status: 'done' as const, timing: '', steps: [], output: '', rawLog: [], startedAt: '2026-11-24T10:00:00Z', place: 'local' as const }
    const online = toOnlineRunRecord(onlineRun)
    expect(mergeRunsByPlace([local], [online], 'all').map((record) => record.id)).toEqual(['l', online.id])
    expect(mergeRunsByPlace([local], [online], 'online')).toEqual([online])
    expect(toPlaceFilter('online')).toBe('online')
    expect(toPlaceFilter('elsewhere')).toBe('all')
  })
})

describe('deployStepViews', () => {
  it('shows every step waiting before anything happened and while it runs', () => {
    expect(deployStepViews({}, false)).toEqual({ preparing: 'pending', secrets: 'pending', starting: 'pending', checking: 'pending' })
    expect(deployStepViews({ preparing: 'done', secrets: 'running' }, false).secrets).toBe('running')
  })

  it('marks the running step as the one that failed', () => {
    const views = deployStepViews({ preparing: 'done', secrets: 'running' }, true)
    expect(views).toEqual({ preparing: 'done', secrets: 'failed', starting: 'pending', checking: 'pending' })
  })

  it('marks the first step when it failed before any event came', () => {
    expect(deployStepViews({}, true).preparing).toBe('failed')
    expect(failedDeployStep({})).toBe('preparing')
  })

  it('keeps a step the backend already reported as failed', () => {
    const views = deployStepViews({ preparing: 'done', secrets: 'done', starting: 'failed' }, true)
    expect(views.starting).toBe('failed')
    expect(views.checking).toBe('pending')
  })
})

describe('describeDeployFailure', () => {
  it('explains a server without a writable folder in plain words', () => {
    const plain = describeDeployFailure('No temporary folder: Permission denied (os error 13) at path "/tmp/.tmptpNJqQ"')
    expect(plain).not.toBeNull()
    expect(plain).not.toMatch(/os error|\/tmp/)
    expect(describeDeployFailure('The app could not make a working folder. /tmp: denied')).toBe(plain)
  })

  it('leaves other messages alone', () => {
    expect(describeDeployFailure('The key was refused')).toBeNull()
  })
})
