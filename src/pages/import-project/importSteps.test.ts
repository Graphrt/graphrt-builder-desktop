import type { ProjectSummary } from '@/api/projectTypes'
import type { Agent } from '@/api/types'
import { canImport, initialSteps, pluginsToInstall, runImport, type ProgressStep } from './importSteps'

function summary(overrides: Partial<ProjectSummary> = {}): ProjectSummary {
  return {
    folder: '/work/corner-shop',
    folderName: 'corner-shop',
    configFile: 'graphrt.yaml',
    mainChoices: [{ file: 'workflows/monthly.yaml', name: 'corner-shop-monthly', description: null }],
    main: { file: 'workflows/monthly.yaml', name: 'corner-shop-monthly', description: null },
    subWorkflows: ['store-total'],
    promptFiles: ['rules/note.md'],
    plugins: [
      { name: 'shop_sales', version: '0.1.0', description: '', folder: 'plugins/shop_sales', command: 'python3', used: true, approved: false, problem: null },
      { name: 'unused', version: '0.1.0', description: '', folder: 'plugins/unused', command: 'python3', used: false, approved: false, problem: null },
    ],
    credentials: [],
    envFile: null,
    unusedSettings: [],
    problems: [],
    ...overrides,
  }
}

const agent = { id: 'a1', name: 'Corner shop monthly' } as Agent

describe('import steps', () => {
  it('installs only the used plugins that are not installed from the folder yet', () => {
    expect(pluginsToInstall(summary()).map((plugin) => plugin.name)).toEqual(['shop_sales'])
    expect(initialSteps(summary()).map((step) => step.key)).toEqual(['plugin:shop_sales', 'agent'])
  })

  it('needs a main workflow, no problem and the approval of plugins', () => {
    expect(canImport(summary(), false)).toBe(false)
    expect(canImport(summary(), true)).toBe(true)
    expect(canImport(summary({ main: null }), true)).toBe(false)
    expect(canImport(summary({ problems: ['a prompt file is missing'] }), true)).toBe(false)
    expect(canImport(summary({ plugins: [] }), false)).toBe(true)
  })

  it('reports each step and makes the agent last', async () => {
    const seen: ProgressStep[][] = []
    const linked: string[] = []
    const made = await runImport(
      summary(),
      { linkPlugin: async (folder) => linked.push(folder), makeAgent: async () => agent },
      String,
      (steps) => seen.push(steps),
    )
    expect(made).toBe(agent)
    expect(linked).toEqual(['plugins/shop_sales'])
    expect(seen.at(-1)?.map((step) => step.status)).toEqual(['done', 'done'])
  })

  it('stops at a failing plugin and says why', async () => {
    const seen: ProgressStep[][] = []
    const makeAgent = vi.fn(async () => agent)
    await expect(
      runImport(summary(), { linkPlugin: () => Promise.reject(new Error('uv is not installed')), makeAgent }, (error) => (error as Error).message, (steps) => seen.push(steps)),
    ).rejects.toThrow('uv is not installed')
    expect(makeAgent).not.toHaveBeenCalled()
    expect(seen.at(-1)).toEqual([
      { key: 'plugin:shop_sales', plugin: 'shop_sales', status: 'failed', error: 'uv is not installed' },
      { key: 'agent', status: 'waiting' },
    ])
  })
})
