import { afterEach, describe, expect, it, vi } from 'vitest'
import { setHostKindForTests } from '..'
import { canHostShowSettingsSection, settingsSectionKeys } from '@/lib/settings'
import { getCredentialStoreName, getCredentialStoreShortName } from '@/lib/platform'
import { isConnectionsTabShown } from '@/pages/connections/connectionsTabs'
import { canImportProjects, canPickProjectFolder } from '@/api/projects'
import { isUpdaterAvailable } from '@/api/updates'
import { pathsOfPageFiles, picksFilesInPage } from '@/api/fileDrop'
import { offersProjectImport } from '@/api/projects'
import { placeFilterOptions } from '@/pages/runs/onlineRuns'
import { webHost } from '../web'
import { hostCan } from '..'
import { getLocale, setLocale } from '@/i18n/locale'
import { saveLocale, STUDIO_LOCALE_STORAGE_KEY, syncLocaleWithSettings } from '@/i18n/persistLocale'
import { deriveGettingStartedSteps } from '@/pages/home-dashboard/gettingStarted'
import { buildModelConnections } from '@/pages/connections/modelConnections'

afterEach(() => {
  setHostKindForTests(null)
  vi.restoreAllMocks()
})

describe('what Graphrt Studio hides (plan §5)', () => {
  it('keeps only the Settings sections that are not about this computer', () => {
    setHostKindForTests('web')
    expect(settingsSectionKeys.filter(canHostShowSettingsSection)).toEqual(['general', 'notifications', 'remote', 'about'])
    setHostKindForTests('tauri')
    expect(settingsSectionKeys.filter(canHostShowSettingsSection)).toEqual(settingsSectionKeys)
    setHostKindForTests('sample')
    expect(settingsSectionKeys.filter(canHostShowSettingsSection)).toEqual(settingsSectionKeys)
  })

  it('hides the Online accounts tab of Connections', () => {
    setHostKindForTests('web')
    expect(isConnectionsTabShown('online', null)).toBe(false)
    expect(isConnectionsTabShown('models', null)).toBe(true)
    setHostKindForTests('tauri')
    expect(isConnectionsTabShown('online', null)).toBe(true)
  })

  it('says keys are kept on the team server instead of the keychain', () => {
    setHostKindForTests('web')
    expect(getCredentialStoreName('macos')).toBe('the team server, encrypted')
    expect(getCredentialStoreShortName('linux')).toBe('team server')
    setHostKindForTests('tauri')
    expect(getCredentialStoreName('macos')).toBe('macOS Keychain')
  })

  it('picks files in the page, imports zips and links but no folders, and never updates itself', () => {
    setHostKindForTests('web')
    expect(picksFilesInPage()).toBe(true)
    expect(canImportProjects()).toBe(true)
    expect(canPickProjectFolder()).toBe(false)
    expect(isUpdaterAvailable()).toBe(false)
    setHostKindForTests('tauri')
    expect(picksFilesInPage()).toBe(false)
    expect(canImportProjects()).toBe(true)
    expect(canPickProjectFolder()).toBe(true)
    expect(isUpdaterAvailable()).toBe(true)
  })

  it('uploads files picked in the page and keeps names in the preview', async () => {
    const upload = vi.spyOn(webHost.files, 'upload').mockResolvedValue(['uploads/s1/a.pdf'])
    const picked = [new File(['%PDF'], 'a.pdf')]
    setHostKindForTests('web')
    await expect(pathsOfPageFiles(picked)).resolves.toEqual(['uploads/s1/a.pdf'])
    expect(upload).toHaveBeenCalledWith(picked)
    setHostKindForTests('sample')
    await expect(pathsOfPageFiles(picked)).resolves.toEqual(['a.pdf'])
  })

  it('turns a failed upload into a backend error', async () => {
    vi.spyOn(webHost.files, 'upload').mockRejectedValue({ code: 'invalid_input', message: 'File too large' })
    setHostKindForTests('web')
    await expect(pathsOfPageFiles([new File(['x'], 'big.pdf')])).rejects.toMatchObject({ code: 'invalid_input', message: 'File too large' })
  })

  it('offers Import everywhere, Studio included', () => {
    setHostKindForTests('web')
    expect(offersProjectImport()).toBe(true)
    setHostKindForTests('sample')
    expect(offersProjectImport()).toBe(true)
  })

  it('names the Runs filter after the editor and the API', () => {
    setHostKindForTests('web')
    expect(placeFilterOptions.map((option) => option.label)).toEqual(['All', 'Tested in the editor', 'Through the API'])
    setHostKindForTests('tauri')
    expect(placeFilterOptions.map((option) => option.label)).toEqual(['All', 'On this computer', 'Online'])
  })

  it('keeps the UI language in the browser instead of the team server', async () => {
    setHostKindForTests('web')
    const invoke = vi.spyOn(webHost, 'invoke')
    await saveLocale('id')
    expect(window.localStorage.getItem(STUDIO_LOCALE_STORAGE_KEY)).toBe('id')
    setLocale('en')
    await syncLocaleWithSettings()
    expect(getLocale()).toBe('id')
    expect(invoke).not.toHaveBeenCalled()
    setLocale('en')
    window.localStorage.removeItem(STUDIO_LOCALE_STORAGE_KEY)
  })

  it('ends Getting started at a passed test and hides Ollama but keeps Knowledge', () => {
    const sources = { providerStatuses: [], agents: [], runs: [], triggers: [], pluginRequirements: new Map(), agentIdsNeedingSetup: new Set<string>() }
    setHostKindForTests('web')
    expect(deriveGettingStartedSteps(sources).map((step) => step.id)).toEqual(['model', 'agent', 'plugins', 'test'])
    expect(buildModelConnections([{ provider: 'ollama', configured: true, baseUrl: 'http://localhost:11434', localCli: null }], null).map((card) => card.provider)).toEqual([])
    expect(hostCan('knowledgeBases')).toBe(true)
    setHostKindForTests('tauri')
    expect(deriveGettingStartedSteps(sources).map((step) => step.id)).toContain('schedule')
    expect(buildModelConnections([{ provider: 'ollama', configured: true, baseUrl: 'http://localhost:11434', localCli: null }], null).map((card) => card.provider)).toEqual(['ollama'])
    expect(hostCan('knowledgeBases')).toBe(true)
  })
})
