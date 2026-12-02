import { afterEach, describe, expect, it, vi } from 'vitest'
import { setHostKindForTests } from '..'
import { canHostShowSettingsSection, settingsSectionKeys } from '@/lib/settings'
import { getCredentialStoreName, getCredentialStoreShortName } from '@/lib/platform'
import { isConnectionsTabShown } from '@/pages/connections/connectionsTabs'
import { canImportProjects } from '@/api/projects'
import { isUpdaterAvailable } from '@/api/updates'
import { pathsOfPageFiles, picksFilesInPage } from '@/api/fileDrop'
import { offersProjectImport } from '@/api/projects'
import { placeFilterOptions } from '@/pages/runs/onlineRuns'
import { webHost } from '../web'

afterEach(() => {
  setHostKindForTests(null)
  vi.restoreAllMocks()
})

describe('what Graphrt Studio hides (plan §5)', () => {
  it('keeps only the Settings sections that are not about this computer', () => {
    setHostKindForTests('web')
    expect(settingsSectionKeys.filter(canHostShowSettingsSection)).toEqual(['general', 'remote', 'about'])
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

  it('picks files in the page, never imports folders and never updates itself', () => {
    setHostKindForTests('web')
    expect(picksFilesInPage()).toBe(true)
    expect(canImportProjects()).toBe(false)
    expect(isUpdaterAvailable()).toBe(false)
    setHostKindForTests('tauri')
    expect(picksFilesInPage()).toBe(false)
    expect(canImportProjects()).toBe(true)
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

  it('offers Import everywhere but Studio', () => {
    setHostKindForTests('web')
    expect(offersProjectImport()).toBe(false)
    setHostKindForTests('sample')
    expect(offersProjectImport()).toBe(true)
  })

  it('names the Runs filter after the editor and the API', () => {
    setHostKindForTests('web')
    expect(placeFilterOptions.map((option) => option.label)).toEqual(['All', 'Tested in the editor', 'Through the API'])
    setHostKindForTests('tauri')
    expect(placeFilterOptions.map((option) => option.label)).toEqual(['All', 'On this computer', 'Online'])
  })
})
