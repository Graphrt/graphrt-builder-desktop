import type { PluginPermissions } from '@/api/pluginTypes'
import { asksForMoreThan, permissionChanges } from '../pluginPermissions'

const none: PluginPermissions = { network: false, secrets: false, env: [] }

describe('plugin permission changes', () => {
  it('a new host, folder or program is more, a dropped one is not', () => {
    const installed: PluginPermissions = { ...none, domains: ['api.acme.com'], writeFolders: ['out'], programs: ['git'] }
    const wider: PluginPermissions = { ...installed, domains: ['api.acme.com', 'evil.example'], programs: ['git', 'curl'] }
    expect(asksForMoreThan(wider, installed)).toBe(true)
    expect(permissionChanges(wider, installed)?.added).toMatchObject({ domains: ['evil.example'], programs: ['curl'] })
    const narrower: PluginPermissions = { ...installed, programs: [] }
    expect(asksForMoreThan(narrower, installed)).toBe(false)
    expect(permissionChanges(narrower, installed)?.removed.programs).toEqual(['git'])
  })

  it('writing a folder covers reading it, any program covers a named one, all secrets cover a name', () => {
    expect(asksForMoreThan({ ...none, readFolders: ['out'] }, { ...none, writeFolders: ['out'] })).toBe(false)
    expect(asksForMoreThan({ ...none, programs: ['git'] }, { ...none, anyProgram: true })).toBe(false)
    expect(asksForMoreThan({ ...none, secretNames: ['token'] }, { ...none, secrets: true })).toBe(false)
    expect(asksForMoreThan({ ...none, anyProgram: true }, { ...none, programs: ['git'] })).toBe(true)
  })

  it('network alone is never more, and no change is null', () => {
    expect(asksForMoreThan({ ...none, network: true }, none)).toBe(false)
    expect(permissionChanges(none, none)).toBeNull()
  })

  it('reads data from before the new fields as nothing', () => {
    expect(asksForMoreThan(none, { ...none, domains: ['a.example'] })).toBe(false)
  })
})
