import { afterEach, describe, expect, it } from 'vitest'
import { getHost, isTauriWindow, sampleHost, selectHostKind, tauriHost } from '..'

function setTauriWindow(inside: boolean) {
  const globalWindow = window as unknown as Record<string, unknown>
  if (inside) globalWindow.__TAURI_INTERNALS__ = {}
  else delete globalWindow.__TAURI_INTERNALS__
}

afterEach(() => setTauriWindow(false))

describe('selectHostKind', () => {
  it('picks tauri inside the Tauri window, whatever the build', () => {
    expect(selectHostKind({ sampleBackendBuilt: true, insideTauriWindow: true })).toBe('tauri')
    expect(selectHostKind({ sampleBackendBuilt: false, insideTauriWindow: true })).toBe('tauri')
  })

  it('picks the sample host in a browser when the build has the sample backend', () => {
    expect(selectHostKind({ sampleBackendBuilt: true, insideTauriWindow: false })).toBe('sample')
  })

  it('keeps tauri in a production build, which has no sample backend', () => {
    expect(selectHostKind({ sampleBackendBuilt: false, insideTauriWindow: false })).toBe('tauri')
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
    expect(tauriHost.capabilities).toEqual({ nativeFileDialogs: true, windowFileDrop: true, updater: true })
    expect(sampleHost.kind).toBe('sample')
    expect(sampleHost.capabilities).toEqual({ nativeFileDialogs: false, windowFileDrop: false, updater: false })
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
