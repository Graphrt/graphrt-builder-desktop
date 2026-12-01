import type { ProjectPlugin, ProjectSummary } from '@/api/projectTypes'
import type { Agent } from '@/api/types'

/** One line of the import progress list. */
export type StepStatus = 'waiting' | 'running' | 'done' | 'failed'

export interface ProgressStep {
  /** `environment:<name>`, `plugin:<name>` or `agent`. */
  key: string
  status: StepStatus
  /** The plugin's name, for plugin and environment steps. */
  plugin?: string
  /** For environment steps: what is prepared ("python 3.12.13"). */
  environment?: string
  /** Plain-words reason of a failed step. */
  error?: string
}

/** The plugins the import installs: used by the workflows, usable, not installed from this folder yet. */
export function pluginsToInstall(summary: ProjectSummary): ProjectPlugin[] {
  return summary.plugins.filter((plugin) => plugin.used && plugin.problem === null && !plugin.approved)
}

/**
 * Whether "Import project" can be pressed: a main workflow, no problem, and the person's
 * approval when plugins will be installed.
 */
export function canImport(summary: ProjectSummary, pluginsApproved: boolean): boolean {
  if (summary.main === null || summary.problems.length > 0) return false
  return pluginsToInstall(summary).length === 0 || pluginsApproved
}

/** The progress list before anything ran: each plugin, then the agent. */
export function initialSteps(summary: ProjectSummary): ProgressStep[] {
  return [
    ...pluginsToInstall(summary).flatMap((plugin): ProgressStep[] => [
      ...(plugin.environment ? [{ key: `environment:${plugin.name}`, plugin: plugin.name, environment: plugin.environment, status: 'waiting' as const }] : []),
      { key: `plugin:${plugin.name}`, plugin: plugin.name, status: 'waiting' },
    ]),
    { key: 'agent', status: 'waiting' },
  ]
}

export interface ImportBackend {
  prepareEnvironment: (pluginFolder: string) => Promise<unknown>
  linkPlugin: (pluginFolder: string) => Promise<unknown>
  makeAgent: () => Promise<Agent>
}

/**
 * Prepares each plugin's Python environment and installs the plugins one by one, then makes the agent, reporting every step. Stops at the
 * first failure (the step says why) and rethrows it.
 *
 * @returns The new agent
 */
export async function runImport(
  summary: ProjectSummary,
  backend: ImportBackend,
  describe: (error: unknown) => string,
  onProgress: (steps: ProgressStep[]) => void,
): Promise<Agent> {
  let steps = initialSteps(summary)
  const set = (key: string, change: Partial<ProgressStep>) => {
    steps = steps.map((step) => (step.key === key ? { ...step, ...change } : step))
    onProgress(steps)
  }
  onProgress(steps)
  const run = async <T>(key: string, work: () => Promise<T>): Promise<T> => {
    set(key, { status: 'running' })
    try {
      const result = await work()
      set(key, { status: 'done' })
      return result
    } catch (error) {
      set(key, { status: 'failed', error: describe(error) })
      throw error
    }
  }
  for (const plugin of pluginsToInstall(summary)) {
    if (plugin.environment) await run(`environment:${plugin.name}`, () => backend.prepareEnvironment(plugin.folder))
    await run(`plugin:${plugin.name}`, () => backend.linkPlugin(plugin.folder))
  }
  return run('agent', backend.makeAgent)
}
