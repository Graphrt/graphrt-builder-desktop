import type { FileRole, FileRoleSuggestion } from '../types'

const spreadsheetExtensions = ['xlsx', 'xlsm', 'xls', 'csv', 'tsv', 'pptx']
const documentExtensions = ['pdf', 'docx', 'md', 'txt']

/**
 * The browser preview's stand-in for the builder's `suggest_file_roles`: spreadsheets are examples
 * and documents are asked about, which shows both screens without the real classifier (the
 * classifier itself is tested in the backend).
 */
export function suggestSampleFileRoles(_description: string, paths: string[]): FileRoleSuggestion[] {
  return paths.map((path) => {
    const name = path.split(/[\\/]/).pop() ?? path
    const extension = name.split('.').pop()?.toLowerCase() ?? ''
    if (spreadsheetExtensions.includes(extension)) {
      const allowed: FileRole[] = ['example', 'knowledge']
      return { path, name, role: 'example', reason: 'usual_example', allowed }
    }
    if (documentExtensions.includes(extension)) {
      const allowed: FileRole[] = ['context', 'knowledge']
      return { path, name, role: null, reason: 'unclear', allowed }
    }
    return { path, name, role: 'example', reason: 'only_role', allowed: ['example'] }
  })
}
