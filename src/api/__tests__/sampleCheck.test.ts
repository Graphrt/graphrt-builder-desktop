import { beforeEach, describe, expect, it, vi } from 'vitest'

const backend = vi.hoisted(() => ({ callBackend: vi.fn(), real: true }))
vi.mock('../client', () => ({ callBackend: backend.callBackend, hasRealBackend: () => backend.real }))

import { planSampleCheck, writeSampleCheck } from '../sampleCheck'

beforeEach(() => {
  backend.callBackend.mockReset()
  backend.real = true
})

describe('planSampleCheck', () => {
  it('asks the backend what the test would keep for the run', async () => {
    const plan = { agentId: 'a1', files: [], needsConsent: true, evalPath: 'tests/x.sample.eval.yaml' }
    backend.callBackend.mockResolvedValue(plan)
    expect(await planSampleCheck('r1')).toEqual(plan)
    expect(backend.callBackend).toHaveBeenCalledWith('plan_sample_check', { runId: 'r1' })
  })

  it('offers nothing where the backend cannot say (no folder, a run that did not succeed, the sample backend)', async () => {
    backend.callBackend.mockRejectedValue(new Error('this agent is one document'))
    vi.spyOn(console, 'info').mockImplementation(() => undefined)
    expect(await planSampleCheck('r1')).toBeNull()
    backend.real = false
    backend.callBackend.mockClear()
    expect(await planSampleCheck('r1')).toBeNull()
    expect(backend.callBackend).not.toHaveBeenCalled()
  })
})

describe('writeSampleCheck', () => {
  it('sends the consent with the run', async () => {
    backend.callBackend.mockResolvedValue({ paths: ['tests/x.sample.eval.yaml'] })
    await writeSampleCheck('r1', true)
    expect(backend.callBackend).toHaveBeenCalledWith('write_sample_check', { runId: 'r1', consent: true })
  })
})
