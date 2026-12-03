import type { GithubCloneFailure } from '@/api/projectTypes'

/**
 * The fields of "From GitHub", checked as the person types (the backend checks them again in
 * `src-tauri/src/projects/github.rs`, with the same rules).
 */

/** A GitHub repository with the optional branch and folder of a `/tree/...` link. */
export interface GithubSource {
  owner: string
  repo: string
  branch: string | null
  subfolder: string | null
}

/** A field problem the form shows under the field. */
export type GithubFieldProblem = Extract<GithubCloneFailure, 'invalid_url' | 'invalid_branch' | 'invalid_subfolder'>

function stripPrefixIgnoringCase(text: string, prefix: string): string | null {
  return text.slice(0, prefix.length).toLowerCase() === prefix ? text.slice(prefix.length) : null
}

const ownerPattern = /^[A-Za-z0-9](?:[A-Za-z0-9]|-(?=[A-Za-z0-9])){0,38}$/
const repoPattern = /^[A-Za-z0-9._-]{1,100}$/

/**
 * Reads a repository address: `https://github.com/owner/repo(.git)`, without the scheme or with
 * `www.`, `owner/repo`, `git@github.com:owner/repo.git`, or a browser link
 * `https://github.com/owner/repo/tree/<branch>/<folder>`.
 *
 * @returns The repository, or null when it is not a GitHub repository address
 *
 * @example
 * parseGithubRepository('https://github.com/acme/shop/tree/dev/shops') // { owner: 'acme', repo: 'shop', branch: 'dev', subfolder: 'shops' }
 * parseGithubRepository('gitlab.com/acme/shop') // null
 */
export function parseGithubRepository(input: string): GithubSource | null {
  const trimmed = input.trim()
  if (!trimmed || /\s/.test(trimmed)) return null
  let path: string
  if (trimmed.startsWith('git@github.com:')) {
    path = trimmed.slice('git@github.com:'.length)
  } else {
    const schemeLess = stripPrefixIgnoringCase(trimmed, 'https://') ?? stripPrefixIgnoringCase(trimmed, 'http://')
    const rest = schemeLess ?? trimmed
    const githubPath = stripPrefixIgnoringCase(rest, 'github.com/') ?? stripPrefixIgnoringCase(rest, 'www.github.com/')
    if (githubPath !== null) path = githubPath
    else if (schemeLess !== null) return null
    else path = rest
  }
  path = (path.split(/[?#]/)[0] ?? '').replace(/\/+$/, '')
  const [owner = '', rawRepo = '', ...rest] = path.split('/')
  const repo = rawRepo.endsWith('.git') ? rawRepo.slice(0, -'.git'.length) : rawRepo
  if (!ownerPattern.test(owner) || !repoPattern.test(repo) || repo === '.' || repo === '..') return null
  if (rest.length === 0) return { owner, repo, branch: null, subfolder: null }
  const [kind, branch, ...folder] = rest
  if ((kind !== 'tree' && kind !== 'blob') || !branch) return null
  return { owner, repo, branch, subfolder: folder.length > 0 ? folder.join('/') : null }
}

/**
 * A branch name git accepts (the common subset of `git check-ref-format --branch`) that cannot
 * be read as an option.
 */
export function isValidBranch(branch: string): boolean {
  return (
    branch.length > 0 &&
    branch.length <= 255 &&
    /^[A-Za-z0-9._/+-]+$/.test(branch) &&
    !/^[-/.]/.test(branch) &&
    !/[/.]$/.test(branch) &&
    !branch.endsWith('.lock') &&
    !branch.includes('..') &&
    !branch.includes('//') &&
    !branch.includes('/.')
  )
}

/**
 * A folder inside the repository: relative, `/` or `\` separated, without `.`, `..` or `.git`.
 *
 * @returns The folder with `/` separators, '' for none, or null when it is not allowed
 */
export function normalizeSubfolder(folder: string): string | null {
  const trimmed = folder.trim()
  if (!trimmed) return ''
  if (/^[/\\]/.test(trimmed) || trimmed.includes(':')) return null
  const parts = trimmed.split(/[/\\]/).filter((part) => part.length > 0)
  if (parts.some((part) => part === '.' || part === '..' || part === '.git')) return null
  return parts.join('/')
}

/** The first problem of the three fields, or null when they can be sent. */
export function githubFieldProblem(repository: string, branch: string, subfolder: string): GithubFieldProblem | null {
  const source = parseGithubRepository(repository)
  if (!source) return 'invalid_url'
  const typedBranch = branch.trim()
  const effectiveBranch = typedBranch || source.branch
  if (effectiveBranch !== null && !isValidBranch(effectiveBranch)) return 'invalid_branch'
  if (normalizeSubfolder(subfolder.trim() || (source.subfolder ?? '')) === null) return 'invalid_subfolder'
  return null
}
