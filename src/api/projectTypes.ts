import type { AzureCheck } from './types'

/** A workflow file the person can pick as the main workflow (backend `WorkflowChoice`). */
export interface WorkflowChoice {
  /** Relative to the project folder, e.g. "workflows/report.yaml". */
  file: string
  name: string | null
  description: string | null
}

/** A plugin the project brings in its plugin folders (backend `ProjectPlugin`). */
export interface ProjectPlugin {
  name: string
  version: string
  description: string
  /** Its folder, relative to the project folder. */
  folder: string
  /** What it runs, e.g. "uv" or "python3". */
  command: string
  /** The Python environment graphrt prepares for it ("python 3.12.13"), when it declares one. */
  environment: string | null
  /** The main workflow (or one it runs) uses it; only those are installed. */
  used: boolean
  /** Installed from this folder with its current files approved. */
  approved: boolean
  /** Why it cannot be used, in plain words. */
  problem: string | null
}

/** Where a plugin the workflows use comes from (backend `PluginNeedState`). */
export type PluginNeedState = 'project' | 'installed' | 'catalog' | 'newerApp' | 'missing'

/** A plugin the main workflow (or one it runs) uses (backend `PluginNeed`). */
export interface PluginNeed {
  name: string
  /** What people see, e.g. "Excel & CSV". */
  displayName: string
  /** `catalog`: installed when the agent is first tested; `newerApp` and `missing` block the import. */
  state: PluginNeedState
}

/** One credential the project needs (backend `CredentialNeed`); never a value. */
export interface CredentialNeed {
  kind: 'model_provider' | 'workflow_secret'
  /** The provider ("azure-openai") or the variable name. */
  id: string
  /** The names `graphrt run` reads it from, e.g. AZURE_OPENAI_API_KEY. */
  envNames: string[]
  ready: boolean
}

/** The credential file graphrt.yaml names; the app does not read it without consent. */
export interface EnvFileInfo {
  /** As written in graphrt.yaml, e.g. "~/.config/shop/.env". */
  path: string
  exists: boolean
  optional: boolean
}

/** What importing a folder would make (backend `ProjectSummary`). */
export interface ProjectSummary {
  folder: string
  folderName: string
  configFile: string | null
  mainChoices: WorkflowChoice[]
  /** Null while the person has to pick among several main workflows. */
  main: WorkflowChoice | null
  subWorkflows: string[]
  promptFiles: string[]
  plugins: ProjectPlugin[]
  /** Every plugin the workflows use, in the order the steps first use them. */
  neededPlugins: PluginNeed[]
  credentials: CredentialNeed[]
  envFile: EnvFileInfo | null
  /** `model:` of graphrt.yaml applied to every AI step ("azure-openai/gpt-5.4-mini"). */
  modelOverride: string | null
  /** graphrt.yaml settings the app does not apply ("providers", "mcp", ...). */
  unusedSettings: string[]
  /** What stops the import, in plain words. */
  problems: string[]
}

/** What "Use this file" did, by variable name only. */
export interface EnvFileResult {
  saved: string[]
  missing: string[]
  /** Azure's answer when the Azure OpenAI connection in the file did not pass. */
  azureCheck: AzureCheck | null
}

/** The project folder of an imported agent. */
export interface AgentProject {
  folder: string
  main: string
  /** RFC 3339 time of the last read of the folder. */
  readAt: string
  folderExists: boolean
}

/** What preparing a plugin's Python environment did. */
export interface PreparedEnvironment {
  plugin: string
  /** E.g. "python 3.12.13". */
  label: string
}

/** Why "From GitHub" gave no project folder (backend `CloneFailure`); the page words each one. */
export type GithubCloneFailure =
  | 'invalid_url'
  | 'invalid_branch'
  | 'invalid_subfolder'
  | 'git_missing'
  | 'not_found'
  | 'sign_in_needed'
  | 'branch_not_found'
  | 'subfolder_not_found'
  | 'no_project'
  | 'network'
  | 'timed_out'
  | 'archive_invalid'
  | 'archive_unsafe'
  | 'archive_too_large'
  | 'other'

/** What giving back a GitHub copy did (`in_use`: an agent or plugin reads it, kept). */
export type GithubDiscardOutcome = 'removed' | 'in_use' | 'not_a_copy'

/**
 * What "From GitHub" and "Upload zip" give (backend `CloneOutcome`): the project folder of a fresh
 * copy, or why not.
 */
export type GithubCloneOutcome =
  | {
      status: 'cloned'
      /** The project folder in the app's data folder (the copy, or the folder inside it). */
      folder: string
      /** "owner/repo", or the zip's file name. */
      repository: string
      branch: string | null
    }
  | {
      status: 'failed'
      reason: GithubCloneFailure
      /** git's last line, shown small under the message. */
      detail: string | null
    }
