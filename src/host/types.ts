import type { WindowDragDropEvent } from '@/lib/fileDropRouter'
import type { FolderFile, UploadProgress } from './webUpload'

export type { FolderFile, UploadProgress }

/** How an upload goes: `resumable` sends in pieces that continue after a lost connection (large files), `onProgress` draws a bar. */
export interface UploadOptions {
  resumable?: boolean
  onProgress?: (progress: UploadProgress) => void
}

/**
 * What the app runs inside:
 * - `tauri`: the desktop window with the Rust backend on the same computer.
 * - `web`: Graphrt Studio in a browser; the builder server of the team answers over HTTP
 *   (`src/host/web.ts`).
 * - `sample`: the browser preview (`pnpm dev`) and tests, where `src/api/*` answers from the
 *   sample backend.
 */
export type HostKind = 'tauri' | 'web' | 'sample'

/**
 * What the host can do besides calling the backend. Screens check these (through
 * `hostCan` in `src/host/index.ts`) instead of asking which host it is, so a feature that
 * needs the person's own computer hides in Studio without hiding in the desktop app.
 */
export interface HostCapabilities {
  /** System open and save dialogs that answer with absolute paths. */
  nativeFileDialogs: boolean
  /** Files dragged onto the window arrive with their real paths. */
  windowFileDrop: boolean
  /** Files picked or dropped in the page are uploaded to the server, which answers with paths it can read. */
  fileUploads: boolean
  /** The app can check for, download and install a newer version of itself. */
  updater: boolean
  /** Models that run on this computer (Ollama on localhost, local model downloads). */
  localModels: boolean
  /** The graphrt command line tool installed on this computer. */
  localCli: boolean
  /** Plugins installed from a folder or archive on this computer, and their runtime installed by the person. */
  localPlugins: boolean
  /** Opening this computer's builder from a phone (Settings > Phone access). */
  phoneAccess: boolean
  /** Keys and secrets are saved in the operating system keyring of this computer. */
  osKeyring: boolean
  /** Put it online to Fly, Cloud Run, Azure, Kubernetes or an own server from this computer. */
  cloudDeploy: boolean
  /**
   * The app keeps running on this computer: schedules, chat channels from the laptop, the menu
   * bar or tray, launch at login, keep awake and system notifications.
   */
  backgroundRunner: boolean
  /** Joining a team server by hand (Settings > Team server); in Studio the sign-in is the team. */
  teamServerSettings: boolean
  /**
   * The app's data folder is on this computer: local crash reports, "Delete all data", showing the
   * data folder or a run's files in the file manager.
   */
  localDataFolder: boolean
  /** Knowledge bases (files, folders and websites agents look things up in). */
  knowledgeBases: boolean
  /**
   * Who did what with the team's agents: the team's activity, who started a run, comments on runs.
   * Studio only; a person alone on this computer has no team. Needs the server to answer the
   * commands of docs/business-view.md, and shows nothing when it does not.
   */
  teamCollaboration: boolean
  /**
   * Agents go online by Publish as API on AWS Lambda (Graphrt Studio), where nothing keeps running between two
   * calls: a schedule is an EventBridge schedule set when publishing, and Slack answers by the Events API.
   */
  publishAsApi: boolean
}

/** The name of one capability. */
export type HostCapability = keyof HostCapabilities

/** A file type filter of an open or save dialog. */
export interface DialogFilter {
  name: string
  /** Extensions without the dot, e.g. `['pdf', 'docx']`. */
  extensions: string[]
}

export interface OpenDialogOptions {
  title: string
  multiple: boolean
  /** Pick folders instead of files. */
  directory?: boolean
  /** With `directory`: grant access to the folder's contents too. */
  recursive?: boolean
  /** Show a "New folder" button. */
  canCreateDirectories?: boolean
  filters?: DialogFilter[]
}

export interface SaveDialogOptions {
  title: string
  /** The suggested absolute path. */
  defaultPath: string
  filters?: DialogFilter[]
}

/** Progress of an update download, as the updater reports it. */
export type UpdateDownloadEvent = { event: 'Started'; data: { contentLength?: number } } | { event: 'Progress'; data: { chunkLength: number } } | { event: 'Finished' }

/** A newer version found by {@link HostUpdater.check}; it holds a backend resource until closed. */
export interface HostUpdate {
  version: string
  currentVersion: string
  /** Release notes (Markdown), when the release has any. */
  body?: string
  /** Publish date (RFC 3339), when known. */
  date?: string
  download(onEvent: (event: UpdateDownloadEvent) => void): Promise<void>
  install(): Promise<void>
  close(): Promise<void>
}

export interface HostUpdater {
  /** Resolves to null when this version is the latest. */
  check(): Promise<HostUpdate | null>
  /** Restarts the app (after an install). */
  relaunch(): Promise<void>
}

/**
 * A per-call progress stream passed as a command argument; the backend sends messages to it
 * while the command runs (e.g. building an agent).
 */
export interface ProgressChannel<Message> {
  readonly id: number
  onmessage: (message: Message) => void
}

/**
 * Whether this browser gets push notifications from the server (Graphrt Studio):
 * `unsupported` (no service worker or Notification API), `insecure` (not https), `server_off`
 * (the server has no push key), `blocked` (the person denied it in the browser), `off`, `on`.
 */
export type PushState = 'unsupported' | 'insecure' | 'server_off' | 'blocked' | 'off' | 'on'

/** Browser push notifications for this browser; only the web host has them. */
export interface HostPush {
  state(): Promise<PushState>
  /** Asks for permission, subscribes this browser and tells the server. @throws Error with a reason in words */
  enable(): Promise<void>
  disable(): Promise<void>
}

/**
 * Everything the frontend needs from the window it runs in. `src/api/*` reaches the backend
 * and the operating system only through this interface (see `src/host/index.ts`).
 */
export interface Host {
  kind: HostKind
  capabilities: HostCapabilities
  /**
   * Runs a backend command. Argument keys are camelCase.
   *
   * @throws unknown - the backend's raw error; `src/api/client.ts` turns it into a `BackendError`
   */
  invoke<Result>(command: string, commandArguments?: Record<string, unknown>): Promise<Result>
  /** Subscribes to a backend event; resolves to an unsubscribe function. */
  listen<Payload>(eventName: string, onPayload: (payload: Payload) => void): Promise<() => void>
  createProgressChannel<Message>(onMessage: (message: Message) => void): Promise<ProgressChannel<Message>>
  dialogs: {
    /** Resolves to the picked absolute paths, empty when the dialog was closed. */
    open(options: OpenDialogOptions): Promise<string[]>
    /** Resolves to the chosen absolute path, or null when the dialog was closed. */
    save(options: SaveDialogOptions): Promise<string | null>
  }
  paths: {
    /**
     * Where a command saves `fileName` for the person: the absolute path in the Downloads folder
     * on the desktop, a path in the server's download folder of the session in Studio (handed to
     * the browser with {@link Host.files}.`download`).
     */
    inDownloads(fileName: string): Promise<string>
  }
  files: {
    /**
     * Sends files picked or dropped in the page to the backend and resolves to paths it can
     * read, in the same order. Only hosts with the `fileUploads` capability do.
     */
    upload(files: readonly File[], options?: UploadOptions): Promise<string[]>
    /**
     * Sends the files of a folder (or several files picked together) into one folder on the server,
     * in pieces that continue after a lost connection, and resolves to the folder's path (a knowledge
     * source of kind folder). Only hosts with the `fileUploads` capability do.
     */
    uploadFolder(files: readonly FolderFile[], options?: UploadOptions): Promise<string>
    /**
     * Hands a file the backend wrote (e.g. to {@link Host.paths}.`inDownloads`) to the person:
     * a browser download in Studio. Hosts without `fileUploads` have nothing to do (the file is
     * already on the person's computer).
     */
    download(path: string): Promise<void>
  }
  /** Subscribes to files dragged over and dropped on the window (positions in CSS pixels). */
  onWindowDragDrop(onEvent: (event: WindowDragDropEvent) => void): Promise<() => void>
  app: {
    version(): Promise<string>
  }
  updater: HostUpdater
  /** Browser push (Graphrt Studio); null where the operating system's notifications are used instead. */
  push: HostPush | null
}
