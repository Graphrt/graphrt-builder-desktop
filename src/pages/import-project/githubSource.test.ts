import { describe, expect, it } from 'vitest'
import { githubFieldProblem, isValidBranch, normalizeSubfolder, parseGithubRepository } from './githubSource'

describe('parseGithubRepository', () => {
  it.each([
    'https://github.com/Graphrt/corner-shop',
    'https://github.com/Graphrt/corner-shop.git',
    'https://github.com/Graphrt/corner-shop/',
    'http://github.com/Graphrt/corner-shop',
    'https://www.github.com/Graphrt/corner-shop',
    'HTTPS://GitHub.com/Graphrt/corner-shop',
    'github.com/Graphrt/corner-shop',
    'Graphrt/corner-shop',
    '  Graphrt/corner-shop  ',
    'git@github.com:Graphrt/corner-shop.git',
    'https://github.com/Graphrt/corner-shop?tab=readme#top',
  ])('reads %s', (input) => {
    expect(parseGithubRepository(input)).toEqual({ owner: 'Graphrt', repo: 'corner-shop', branch: null, subfolder: null })
  })

  it('reads the branch and folder of a browser link', () => {
    expect(parseGithubRepository('https://github.com/acme/projects/tree/dev/shops/corner')).toEqual({ owner: 'acme', repo: 'projects', branch: 'dev', subfolder: 'shops/corner' })
    expect(parseGithubRepository('https://github.com/acme/projects/tree/v2')).toEqual({ owner: 'acme', repo: 'projects', branch: 'v2', subfolder: null })
  })

  it.each([
    '',
    'corner-shop',
    'https://gitlab.com/acme/shop',
    'gitlab.com/acme/shop',
    'https://github.com/acme',
    'https://github.com/acme/shop/issues/3',
    'acme/shop extra',
    '-acme/shop',
    'acme-/shop',
    'ac--me/shop',
    'acme/..',
    'acme/shop;rm',
    'file:///etc/acme/shop',
    'ssh://git@github.com/acme/shop',
    'https://user:token@github.com/acme/shop',
    'git@gitlab.com:acme/shop.git',
  ])('refuses %j', (input) => {
    expect(parseGithubRepository(input)).toBeNull()
  })
})

describe('isValidBranch', () => {
  it.each(['main', 'release/1.2', 'feature_x', 'v1.0.3', 'a+b'])('accepts %s', (branch) => {
    expect(isValidBranch(branch)).toBe(true)
  })
  it.each(['', '-delete', '--upload-pack=x', 'a..b', 'a b', 'ends/', 'ends.', 'x.lock', '/start', 'a//b', 'a/.b', 'a~1', 'a^', 'a:b', 'a\\b'])('refuses %j', (branch) => {
    expect(isValidBranch(branch)).toBe(false)
  })
})

describe('normalizeSubfolder', () => {
  it('keeps folders inside the repository', () => {
    expect(normalizeSubfolder('')).toBe('')
    expect(normalizeSubfolder('shops/corner')).toBe('shops/corner')
    expect(normalizeSubfolder('shops\\corner\\')).toBe('shops/corner')
    expect(normalizeSubfolder('.github/workflows')).toBe('.github/workflows')
  })
  it.each(['/etc', '\\share', 'C:\\x', '../outside', 'shops/../../x', './shops', '.git/hooks'])('refuses %j', (folder) => {
    expect(normalizeSubfolder(folder)).toBeNull()
  })
})

describe('githubFieldProblem', () => {
  it('names the first field to fix', () => {
    expect(githubFieldProblem('acme/shop', '', '')).toBeNull()
    expect(githubFieldProblem('not a repo', '', '')).toBe('invalid_url')
    expect(githubFieldProblem('acme/shop', '-x', '')).toBe('invalid_branch')
    expect(githubFieldProblem('acme/shop', '', '../x')).toBe('invalid_subfolder')
  })
  it('checks the branch and folder of a link unless a field replaces them', () => {
    expect(githubFieldProblem('https://github.com/acme/shop/tree/a..b', '', '')).toBe('invalid_branch')
    expect(githubFieldProblem('https://github.com/acme/shop/tree/a..b', 'main', '')).toBeNull()
  })
})
