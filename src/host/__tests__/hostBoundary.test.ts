import { readFileSync, readdirSync, statSync } from 'node:fs'
import { join, relative, sep } from 'node:path'

/**
 * The frontend reaches Tauri only through `src/host` (see `src/host/tauri.ts`), so another host
 * (a web build) can replace it. This test fails on any `@tauri-apps/*` import outside
 * `src/host`, in production code and tests alike (tests mock `@/host` instead).
 */

const sourceRoot = join(__dirname, '..', '..')
const tauriImport = /from\s+'@tauri-apps\/[^']*'|import\(\s*'@tauri-apps\/[^']*'\s*\)|vi\.mock\(\s*'@tauri-apps\//

function listSourceFiles(directory: string): string[] {
  return readdirSync(directory).flatMap((entry) => {
    const entryPath = join(directory, entry)
    if (statSync(entryPath).isDirectory()) return listSourceFiles(entryPath)
    return /\.(ts|tsx)$/.test(entry) ? [entryPath] : []
  })
}

describe('host boundary', () => {
  it('imports @tauri-apps only from src/host', () => {
    const offenders = listSourceFiles(sourceRoot)
      .map((filePath) => ({ filePath, posixPath: relative(sourceRoot, filePath).split(sep).join('/') }))
      .filter(({ posixPath }) => !posixPath.startsWith('host/'))
      .filter(({ filePath }) => tauriImport.test(readFileSync(filePath, 'utf8')))
      .map(({ posixPath }) => posixPath)
    expect(offenders).toEqual([])
  })
})
