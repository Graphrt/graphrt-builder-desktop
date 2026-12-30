import { detectDesktopPlatform } from '@/lib/platform'
import { dragPositionInCssPixels } from './dragPosition'
import type { Host, OpenDialogOptions } from './types'

/**
 * The desktop window: the Rust backend through Tauri `invoke`, events and channels, plus the
 * Tauri plugins the frontend uses (dialog, updater). This is the only file that
 * imports `@tauri-apps/*` (enforced by `src/host/__tests__/hostBoundary.test.ts`). Every
 * module is imported on first use, so the browser preview never loads them.
 */

async function openDialog(options: OpenDialogOptions): Promise<string[]> {
  const { open } = await import('@tauri-apps/plugin-dialog')
  const picked = await open(options)
  if (!picked) return []
  return Array.isArray(picked) ? picked : [picked]
}

export const tauriHost: Host = {
  kind: 'tauri',
  capabilities: {
    nativeFileDialogs: true,
    windowFileDrop: true,
    fileUploads: false,
    updater: true,
    localModels: true,
    localCli: true,
    localPlugins: true,
    phoneAccess: true,
    osKeyring: true,
    cloudDeploy: true,
    backgroundRunner: true,
    teamServerSettings: true,
    localDataFolder: true,
    knowledgeBases: true,
    teamCollaboration: false,
    publishAsApi: false,
  },

  async invoke<Result>(command: string, commandArguments?: Record<string, unknown>): Promise<Result> {
    const { invoke } = await import('@tauri-apps/api/core')
    return invoke<Result>(command, commandArguments)
  },

  async listen<Payload>(eventName: string, onPayload: (payload: Payload) => void): Promise<() => void> {
    const { listen } = await import('@tauri-apps/api/event')
    return listen<Payload>(eventName, (event) => onPayload(event.payload))
  },

  async createProgressChannel<Message>(onMessage: (message: Message) => void) {
    const { Channel } = await import('@tauri-apps/api/core')
    const channel = new Channel<Message>()
    channel.onmessage = onMessage
    return channel
  },

  dialogs: {
    open: openDialog,
    async save(options) {
      const { save } = await import('@tauri-apps/plugin-dialog')
      return (await save(options)) ?? null
    },
  },

  paths: {
    async inDownloads(fileName) {
      const { downloadDir, join } = await import('@tauri-apps/api/path')
      return join(await downloadDir(), fileName)
    },
  },

  // Picked and dropped files are already on this computer: their paths are the answer.
  files: {
    upload: async () => {
      throw new Error('The desktop app reads files from their paths; it never uploads them')
    },
    uploadFolder: async () => {
      throw new Error('The desktop app reads folders from their paths; it never uploads them')
    },
    download: async () => {},
  },

  // Tauri reports drags for the whole webview with real filesystem paths and physical pixel
  // positions; the drop zone router hit-tests elements in CSS pixels.
  async onWindowDragDrop(onEvent) {
    const { getCurrentWebview } = await import('@tauri-apps/api/webview')
    return getCurrentWebview().onDragDropEvent(({ payload }) => {
      if (payload.type === 'leave') {
        onEvent({ type: 'leave' })
        return
      }
      const position = dragPositionInCssPixels(payload.position, window.devicePixelRatio || 1, detectDesktopPlatform())
      if (payload.type === 'over') onEvent({ type: 'over', position })
      else onEvent({ type: payload.type, paths: payload.paths, position })
    })
  },

  app: {
    async version() {
      const { getVersion } = await import('@tauri-apps/api/app')
      return getVersion()
    },
  },

  updater: {
    async check() {
      const { check } = await import('@tauri-apps/plugin-updater')
      return check()
    },
    // The backend opens the new version with the computer's own environment and quits
    // (`src-tauri/src/desktop/relaunch.rs`); it answers only when the new version did not open.
    async relaunch() {
      const { invoke } = await import('@tauri-apps/api/core')
      await invoke('relaunch_after_update')
    },
  },
  // The operating system shows the notifications (`SystemNotifier` in the backend).
  push: null,
}
