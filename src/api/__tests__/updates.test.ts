import { checkForUpdate, installUpdateAndRelaunch, UpdateInstalledNotReopenedError } from '@/api/updates'

const install = vi.fn<() => Promise<void>>()
const relaunch = vi.fn<() => Promise<void>>()

vi.mock('@/host', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/host')>()),
  hostCan: () => false,
  getHost: () => ({
    updater: {
      check: async () => ({
        version: '0.4.16',
        currentVersion: '0.4.15',
        download: vi.fn(),
        install,
        close: vi.fn(async () => undefined),
      }),
      relaunch,
    },
  }),
}))

describe('installUpdateAndRelaunch', () => {
  beforeEach(async () => {
    install.mockReset().mockResolvedValue(undefined)
    relaunch.mockReset().mockResolvedValue(undefined)
    await checkForUpdate()
  })

  it('installs, then opens the new version', async () => {
    await installUpdateAndRelaunch()
    expect(install).toHaveBeenCalledTimes(1)
    expect(relaunch).toHaveBeenCalledTimes(1)
  })

  it('tells apart an update that is installed but did not open again', async () => {
    relaunch.mockRejectedValue({ code: 'internal', message: 'the new version ended right after it started (exit status: 127)' })
    const failure = await installUpdateAndRelaunch().catch((error: unknown) => error)
    expect(failure).toBeInstanceOf(UpdateInstalledNotReopenedError)
    expect((failure as UpdateInstalledNotReopenedError).reason).toBe('the new version ended right after it started (exit status: 127)')
    expect(install).toHaveBeenCalledTimes(1)
  })

  it('reports a failed install as such and does not open anything', async () => {
    install.mockRejectedValue(new Error('disk full'))
    const failure = await installUpdateAndRelaunch().catch((error: unknown) => error)
    expect(failure).toBeInstanceOf(Error)
    expect(failure).not.toBeInstanceOf(UpdateInstalledNotReopenedError)
    expect(relaunch).not.toHaveBeenCalled()
  })
})
