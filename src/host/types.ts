import type { WindowDragDropEvent } from '@/lib/fileDropRouter'

/**
 * What the app runs inside. `tauri` is the desktop window with the Rust backend; `sample` is
 * the browser preview (`pnpm dev`) and tests, where `src/api/*` answers from the sample backend.
 */
export type HostKind = 'tauri' | 'sample'

/** What the host can do besides calling the backend. */
export interface HostCapabilities {
  /** System open and save dialogs that answer with absolute paths. */
  nativeFileDialogs: boolean
  /** Files dragged onto the window arrive with their real paths. */
  windowFileDrop: boolean
  /** The app can check for, download and install a newer version of itself. */
  updater: boolean
}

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
    /** The absolute path of `fileName` in the user's Downloads folder. */
    inDownloads(fileName: string): Promise<string>
  }
  /** Subscribes to files dragged over and dropped on the window (positions in CSS pixels). */
  onWindowDragDrop(onEvent: (event: WindowDragDropEvent) => void): Promise<() => void>
  app: {
    version(): Promise<string>
  }
  updater: HostUpdater
}
