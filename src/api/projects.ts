import { callBackend, hasRealBackend } from './client'
import type { InstalledPlugin } from './pluginTypes'
import type {
  AgentProject,
  EnvFileResult,
  GithubAppRepositories,
  GithubAppStatus,
  GithubCloneOutcome,
  GithubDiscardOutcome,
  PreparedEnvironment,
  ProjectFile,
  ProjectSummary,
  PushOutcome,
  PushPreview,
  PushRepositories,
  PushRequest,
  PushStatus,
  SavedProjectFile,
} from './projectTypes'
import type { Agent } from './types'
import { pathsOfPageFiles } from './fileDrop'
import { getHost, hostCan } from '@/host'

/**
 * Import a Graphrt project (Home › Agents › Import). The desktop app reads a folder on the
 * computer (or copies a GitHub repository with git); Graphrt Studio has no folder of the person
 * to read, so the project arrives as an uploaded zip or a public GitHub link and the team
 * server unpacks it into the team's workspace.
 */

/** Whether importing a project is possible here: the desktop app, or Studio (zip and GitHub link). */
export function canImportProjects(): boolean {
  return hasRealBackend() && (hostCan('nativeFileDialogs') || hostCan('fileUploads'))
}

/** Whether the person can choose a folder of projects on their computer (the desktop app only). */
export function canPickProjectFolder(): boolean {
  return hasRealBackend() && hostCan('nativeFileDialogs')
}

/**
 * Whether screens offer "Import" at all: everywhere. The browser preview offers it too (the page
 * explains that importing works in the desktop app or Studio).
 */
export function offersProjectImport(): boolean {
  return true
}

/** The largest zip Studio takes, in bytes (the server's upload limit; the page says so before uploading). */
export const maxProjectZipBytes = 100 * 1024 * 1024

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
  // Studio's server has no git and no GitHub sign-in: it downloads the zip of a public repository.
  const command = hostCan('fileUploads') ? 'download_github_project' : 'clone_github_project'
  return callBackend(command, { repository, branch: branch.trim() || null, subfolder: subfolder.trim() || null })
}

/** What Studio answers when private repositories cannot be imported (no GitHub App on the server, or an older server). */
const githubAppUnavailable: GithubAppStatus = { available: false, canConnect: false, connectUrl: null, installations: [] }

/**
 * Studio: whether private repositories can be imported through the Graphrt GitHub App, and
 * which GitHub accounts the team connected. Everywhere else, and when the server does not know
 * the command, it is "not available": the page then offers the public link and the zip only.
 */
export async function githubAppStatus(): Promise<GithubAppStatus> {
  if (!hostCan('fileUploads')) return githubAppUnavailable
  try {
    const status = await callBackend<GithubAppStatus | null>('github_app_status')
    return status && status.available ? status : githubAppUnavailable
  } catch (error) {
    console.warn('could not read the GitHub connection', error)
    return githubAppUnavailable
  }
}

/**
 * Studio: the repositories the team's GitHub connection can read (private ones included).
 *
 * @throws BackendError - when GitHub or the server cannot answer
 */
export function githubAppRepositories(): Promise<GithubAppRepositories> {
  return callBackend('github_app_repositories')
}

/**
 * Studio: copies one repository of the connection. The server asks GitHub for a read-only key
 * that works for this repository alone and lasts an hour, downloads the zip with it, and
 * unpacks it like an uploaded zip. The key never reaches the page. Same answer as
 * {@link cloneGithubProject}.
 *
 * @param repository - "owner/repo" from {@link githubAppRepositories}
 */
export function downloadGithubAppProject(repository: string, branch: string, subfolder: string): Promise<GithubCloneOutcome> {
  return callBackend('download_github_app_project', { repository, branch: branch.trim() || null, subfolder: subfolder.trim() || null })
}

/** Studio, owners: forgets the team's GitHub connection (the app stays installed on GitHub until it is removed there). */
export function disconnectGithubApp(): Promise<null> {
  return callBackend('github_app_disconnect')
}

/**
 * Studio: uploads the zip the person picked and has the server unpack it into the team's
 * workspace (nothing in it runs). The folder it gives goes to {@link inspectProjectFolder} like
 * a chosen one.
 *
 * @throws BackendError - when the upload fails
 */
export async function importProjectZip(file: File): Promise<GithubCloneOutcome> {
  const [path] = await pathsOfPageFiles([file])
  if (!path) throw { code: 'internal', message: `The Studio server did not take ${file.name}` }
  return callBackend('unpack_project_zip', { path })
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
  // The project card is about a folder on this computer: Studio's agents keep their copy on the team server.
  if (!canPickProjectFolder()) return null
  return callBackend('get_agent_project', { agentId })
}

/** "Reload from folder"; `approvePlugins` installs again the plugins whose files changed. */
export function reloadAgentProject(agentId: string, approvePlugins: boolean): Promise<ProjectSummary> {
  return callBackend('reload_agent_project', { agentId, approvePlugins })
}

/**
 * The files of an agent the builder made with a project folder (long SQL, instructions for the
 * model, the workflow). Empty for an agent that is one document, and in the browser preview.
 */
export async function listAgentFiles(agentId: string): Promise<ProjectFile[]> {
  if (!hasRealBackend()) return []
  return callBackend('list_agent_files', { agentId })
}

/** The text of one file listed by {@link listAgentFiles} (read-only). */
export function readAgentFile(agentId: string, path: string): Promise<string> {
  return callBackend('read_agent_file', { agentId, path })
}

/**
 * The tick on an imported agent's page: the builder may change the files of its project folder
 * when a change is asked for in the chat (off: the change stays in the app).
 */
export function setBuilderWrites(agentId: string, allowed: boolean): Promise<AgentProject | null> {
  return callBackend('set_builder_writes', { agentId, allowed })
}

/**
 * Saves a new text of one SQL or instruction file as a new version of the agent.
 *
 * @param expectedHash - the file's `hash` when it was opened
 * @param baseVersion - the agent's version when it was opened
 * @throws BackendError - `invalid_input` in plain words (a text that changed meanwhile, an empty file),
 *   `version_conflict` when the agent moved on, `builder_busy` while a chat change runs
 */
export function saveProjectFile(
  agentId: string,
  path: string,
  text: string,
  expectedHash: string,
  baseVersion: number,
): Promise<SavedProjectFile> {
  return callBackend('save_project_file', { agentId, path, text, expectedHash, baseVersion })
}

/** A file name from an agent's name: letters, digits and dashes. */
export function zipFileName(agentName: string): string {
  const slug = agentName
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '')
  return `${slug || 'agent'}.zip`
}

/**
 * Exports the project of an agent the builder made as a zip that Import reads again. The desktop app
 * asks where to save it; Graphrt Studio writes it to the session's download folder and the browser
 * downloads it.
 *
 * @returns The path written, or null when the dialog was closed
 */
export async function exportAgentProject(agentId: string, agentName: string, dialogTitle: string): Promise<string | null> {
  const host = getHost()
  const fileName = zipFileName(agentName)
  const defaultPath = await host.paths.inDownloads(fileName)
  if (hostCan('fileUploads')) {
    const written = await callBackend<string>('export_agent_project', { agentId, path: defaultPath })
    await host.files.download(written)
    return written
  }
  const path = await host.dialogs.save({ title: dialogTitle, defaultPath, filters: [{ name: 'Zip', extensions: ['zip'] }] })
  if (!path) return null
  return callBackend('export_agent_project', { agentId, path })
}

/**
 * The state of "Push to GitHub" for an agent: whether this host can push (the computer's GitHub
 * sign-in on the desktop, the team's GitHub connection in Studio), the accounts a new repository
 * may be made under, and where the agent was pushed last. Nobody types a password or a token.
 */
export function githubPushStatus(agentId: string): Promise<PushStatus> {
  return callBackend('github_push_status', { agentId })
}

/** The repositories the connection can push to, for "an existing repository". */
export function githubPushRepositories(): Promise<PushRepositories> {
  return callBackend('github_push_repositories')
}

/** What pushing would change in the destination. Reads GitHub, writes nothing. */
export function previewGithubPush(agentId: string, request: PushRequest): Promise<PushPreview> {
  return callBackend('github_push_preview', { agentId, request })
}

/**
 * Pushes the project (exactly what Export writes) to GitHub. A repository with content gets a
 * pull request unless the person confirmed a push to its default branch.
 */
export function runGithubPush(agentId: string, request: PushRequest): Promise<PushOutcome> {
  return callBackend('github_push_run', { agentId, request })
}
