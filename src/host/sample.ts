import type { Host } from './types'

/**
 * The browser preview (`pnpm dev`) and tests: there is no backend and no operating system to
 * reach. `src/api/*` answers from the sample backend before it gets here (the
 * `__SAMPLE_BACKEND__ && !hasRealBackend()` checks), so these are the fallbacks for calls that
 * have no sample answer: backend calls and system dialogs fail, events and window drops never
 * fire, and Downloads is a display path.
 */

function unavailable(what: string): Error {
  return new Error(`${what} needs the desktop app`)
}

export const sampleHost: Host = {
  kind: 'sample',
  // The preview shows every screen of the design, desktop features included; only what
  // needs a real system (dialogs, window drops, uploads, the updater) is off.
  capabilities: {
    nativeFileDialogs: false,
    windowFileDrop: false,
    fileUploads: false,
    updater: false,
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
    teamCollaboration: true,
    publishAsApi: false,
  },

  invoke: async (command) => {
    throw unavailable(`The backend command ${command}`)
  },
  listen: async () => () => {},
  createProgressChannel: async () => {
    throw unavailable('A progress channel')
  },
  dialogs: {
    open: async () => {
      throw unavailable('The system file picker')
    },
    save: async () => {
      throw unavailable('The system save dialog')
    },
  },
  paths: {
    inDownloads: async (fileName) => `~/Downloads/${fileName}`,
  },
  // The preview keeps picked and dropped files by name; nothing is uploaded or downloaded.
  files: {
    upload: async (files) => files.map((file) => file.name),
    uploadFolder: async (files) => files[0]?.path.split('/')[0] ?? '',
    download: async () => {},
  },
  onWindowDragDrop: async () => () => {},
  app: {
    version: async () => {
      throw unavailable('The app version')
    },
  },
  updater: {
    check: async () => {
      throw unavailable('Checking for updates')
    },
    relaunch: async () => {
      throw unavailable('Restarting the app')
    },
  },
  push: null,
}
