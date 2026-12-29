import type { PermissionChanges, PluginPermissions } from '@/api/pluginTypes'

/**
 * What a plugin asks for, compared like the backend does (`PluginPermissions::added_over` in
 * `src-tauri/src/plugins/models.rs`). The sample backend uses it, and the approval dialog marks what is new with
 * it. What gets installed is still decided by the backend, which refuses an install that asks for more than was approved.
 */

function missing(wanted: string[] | undefined, covered: string[] | undefined): string[] {
  const have = covered ?? []
  return (wanted ?? []).filter((item) => !have.includes(item))
}

/** What `requested` asks for beyond `approved`, as a permissions value that holds only the new part. */
export function permissionsAddedOver(requested: PluginPermissions, approved: PluginPermissions): PluginPermissions {
  return {
    network: false,
    secrets: requested.secrets && !approved.secrets,
    env: missing(requested.env, approved.env),
    secretNames: approved.secrets ? [] : missing(requested.secretNames, approved.secretNames),
    domains: missing(requested.domains, approved.domains),
    // Writing a folder covers reading it.
    readFolders: (requested.readFolders ?? []).filter((path) => !(approved.readFolders ?? []).includes(path) && !(approved.writeFolders ?? []).includes(path)),
    writeFolders: missing(requested.writeFolders, approved.writeFolders),
    programs: approved.anyProgram ? [] : missing(requested.programs, approved.programs),
    anyProgram: Boolean(requested.anyProgram) && !approved.anyProgram,
  }
}

/** Whether `added` (from {@link permissionsAddedOver}) holds anything. */
export function hasPermissions(permissions: PluginPermissions): boolean {
  return (
    permissions.network ||
    permissions.secrets ||
    permissions.env.length > 0 ||
    (permissions.secretNames ?? []).length > 0 ||
    (permissions.domains ?? []).length > 0 ||
    (permissions.readFolders ?? []).length > 0 ||
    (permissions.writeFolders ?? []).length > 0 ||
    (permissions.programs ?? []).length > 0 ||
    Boolean(permissions.anyProgram)
  )
}

/** Whether `requested` asks for something `previous` did not. Network access never counts. */
export function asksForMoreThan(requested: PluginPermissions, previous: PluginPermissions): boolean {
  return hasPermissions(permissionsAddedOver(requested, previous))
}

/** What changes from the installed permissions to the update's; null when nothing does. */
export function permissionChanges(requested: PluginPermissions, installed: PluginPermissions): PermissionChanges | null {
  const added = permissionsAddedOver(requested, installed)
  const removed = permissionsAddedOver(installed, requested)
  return hasPermissions(added) || hasPermissions(removed) ? { added, removed } : null
}
