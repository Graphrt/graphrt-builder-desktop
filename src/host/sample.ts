import type { Host } from './types'

/**
 * The browser preview (`pnpm dev`) and tests: there is no backend and no operating system to
 * reach. `src/api/*` answers from the sample backend before it gets here (the
 * `__SAMPLE_BACKEND__ && !isDesktopApp()` checks), so these are the fallbacks for calls that
 * have no sample answer: backend calls and system dialogs fail, events and window drops never
 * fire, and Downloads is a display path.
 */

function unavailable(what: string): Error {
  return new Error(`${what} needs the desktop app`)
}

export const sampleHost: Host = {
  kind: 'sample',
  capabilities: { nativeFileDialogs: false, windowFileDrop: false, updater: false },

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
}
