import { afterEach, describe, expect, it } from 'vitest'
import { getHost, isTauriWindow, sampleHost, selectHostKind, tauriHost, webHost } from '..'

function setTauriWindow(inside: boolean) {
  const globalWindow = window as unknown as Record<string, unknown>
  if (inside) globalWindow.__TAURI_INTERNALS__ = {}
  else delete globalWindow.__TAURI_INTERNALS__
}

afterEach(() => setTauriWindow(false))

describe('selectHostKind', () => {
  it('picks tauri inside the Tauri window, whatever the build', () => {
    expect(selectHostKind({ sampleBackendBuilt: true, webBuild: false, insideTauriWindow: true })).toBe('tauri')
    expect(selectHostKind({ sampleBackendBuilt: false, webBuild: true, insideTauriWindow: true })).toBe('tauri')
  })

  it('picks the sample host in a browser when the build has the sample backend', () => {
    expect(selectHostKind({ sampleBackendBuilt: true, webBuild: false, insideTauriWindow: false })).toBe('sample')
  })

  it('picks the web host in the Studio build outside the Tauri window', () => {
    expect(selectHostKind({ sampleBackendBuilt: false, webBuild: true, insideTauriWindow: false })).toBe('web')
  })

  it('keeps tauri in a production build, which has no sample backend', () => {
    expect(selectHostKind({ sampleBackendBuilt: false, webBuild: false, insideTauriWindow: false })).toBe('tauri')
  })
})

describe('getHost', () => {
  it('is the sample host in jsdom and the Tauri host once the window has Tauri', () => {
    expect(isTauriWindow()).toBe(false)
    expect(getHost()).toBe(sampleHost)
    setTauriWindow(true)
    expect(isTauriWindow()).toBe(true)
    expect(getHost()).toBe(tauriHost)
  })

  it('gives each host the capabilities of its kind', () => {
    expect(tauriHost.kind).toBe('tauri')
    // The desktop app can do everything but upload (its files are already on the computer) and has no team.
    expect(Object.entries(tauriHost.capabilities).filter(([, can]) => !can).map(([name]) => name)).toEqual(['fileUploads', 'teamCollaboration', 'publishAsApi'])
    expect(sampleHost.kind).toBe('sample')
    expect(sampleHost.capabilities).toMatchObject({ nativeFileDialogs: false, windowFileDrop: false, fileUploads: false, updater: false, phoneAccess: true })
    expect(webHost.kind).toBe('web')
    // Studio uploads files, keeps the team's knowledge and works with a team; no system dialogs, nothing of the person's computer.
    expect(Object.entries(webHost.capabilities).filter(([, can]) => can).map(([name]) => name)).toEqual(['fileUploads', 'knowledgeBases', 'teamCollaboration', 'publishAsApi'])
  })
})

describe('sampleHost', () => {
  it('fails backend calls and system dialogs, which need the desktop app', async () => {
    await expect(sampleHost.invoke('list_agents')).rejects.toThrow('The backend command list_agents needs the desktop app')
    await expect(sampleHost.dialogs.open({ title: 'Pick', multiple: false })).rejects.toThrow('needs the desktop app')
  })

  it('never fires events or window drops, and shows Downloads as a display path', async () => {
    const unsubscribeEvent = await sampleHost.listen('run-event', () => {})
    const unsubscribeDrop = await sampleHost.onWindowDragDrop(() => {})
    expect(() => unsubscribeEvent()).not.toThrow()
    expect(() => unsubscribeDrop()).not.toThrow()
    expect(await sampleHost.paths.inDownloads('agents.json')).toBe('~/Downloads/agents.json')
  })
})
