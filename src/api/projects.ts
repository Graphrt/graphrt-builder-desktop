import { callBackend, hasRealBackend } from './client'
import type { InstalledPlugin } from './pluginTypes'
import type { AgentProject, EnvFileResult, GithubCloneOutcome, GithubDiscardOutcome, PreparedEnvironment, ProjectSummary } from './projectTypes'
import type { Agent } from './types'
import { getHost, hostCan } from '@/host'

/**
 * Import a Graphrt project from a folder (Home › Agents › Import). Desktop app only: the
 * browser preview has no folders to read.
 */

/** Whether importing a project is possible here (the desktop app: Studio has no folders of the person to read). */
export function canImportProjects(): boolean {
  return hasRealBackend() && hostCan('nativeFileDialogs')
}

/**
 * Whether screens offer "Import" at all: not in Studio, where the person's files arrive as
 * uploads and there is no project folder to read. The browser preview offers it (it explains
 * that importing works in the desktop app).
 */
export function offersProjectImport(): boolean {
  return !hostCan('fileUploads')
}

/**
 * Opens the system picker for the project folder.
 *
 * @returns The absolute path, or null when the picker was closed
 */
export async function pickProjectFolder(title: string): Promise<string | null> {
  const [picked = null] = await getHost().dialogs.open({ title, directory: true, multiple: false })
  return picked
}

/**
 * "From GitHub": a shallow copy of the repository in the app's data folder (git's own sign-in
 * or the GitHub CLI's for a private one; no token goes through the app). Nothing from the
 * repository runs. The folder it gives goes to {@link inspectProjectFolder} like a chosen one.
 *
 * @param repository - `https://github.com/owner/repo`, `owner/repo`, or a `/tree/<branch>/<folder>` link
 * @param branch - A branch other than the default one (empty: the default)
 * @param subfolder - The project's folder inside the repository (empty: the top)
 */
export function cloneGithubProject(repository: string, branch: string, subfolder: string): Promise<GithubCloneOutcome> {
  return callBackend('clone_github_project', { repository, branch: branch.trim() || null, subfolder: subfolder.trim() || null })
}

/**
 * Gives back a GitHub copy the wizard no longer needs (left, Check failed, another repository
 * copied): the app removes the whole copy holding `folder`, unless an agent or an installed
 * plugin reads from it. Folders outside the app's copies folder are never touched.
 */
export function discardGithubProject(folder: string): Promise<GithubDiscardOutcome> {
  return callBackend('discard_github_project', { folder })
}

/**
 * What importing `folder` would make. Reads the folder only (never the credential file).
 *
 * @param main - The main workflow (relative path) when the folder has several
 * @throws BackendError - `invalid_input` in plain words for a folder that is not a project
 */
export function inspectProjectFolder(folder: string, main?: string | null): Promise<ProjectSummary> {
  return callBackend('inspect_project_folder', { folder, main: main ?? null })
}

/**
 * Prepares the Python environment of one plugin of the project (Python and its locked
 * packages; the first time this downloads them). Null for a plugin without one.
 */
export function prepareProjectPluginEnvironment(folder: string, main: string, pluginFolder: string): Promise<PreparedEnvironment | null> {
  return callBackend('prepare_project_plugin_environment', { folder, main, pluginFolder })
}

/** Installs one plugin of the project from its folder, approving its files as they are now. */
export function linkProjectPlugin(folder: string, main: string, pluginFolder: string): Promise<InstalledPlugin> {
  return callBackend('link_project_plugin', { folder, main, pluginFolder })
}

/** Makes the agent from the main workflow (its plugins installed first). */
export function importProject(folder: string, main: string): Promise<Agent> {
  return callBackend('import_project', { folder, main })
}

/** "Use this file": the person agreed that the app reads the project's credential file once. */
export function useProjectEnvFile(folder: string, main: string): Promise<EnvFileResult> {
  return callBackend('use_project_env_file', { folder, main })
}

/** The project of an imported agent; null for other agents (and in the browser preview). */
export async function getAgentProject(agentId: string): Promise<AgentProject | null> {
  // Studio imports no folders, so no agent has a project there.
  if (!canImportProjects()) return null
  return callBackend('get_agent_project', { agentId })
}

/** "Reload from folder"; `approvePlugins` installs again the plugins whose files changed. */
export function reloadAgentProject(agentId: string, approvePlugins: boolean): Promise<ProjectSummary> {
  return callBackend('reload_agent_project', { agentId, approvePlugins })
}
