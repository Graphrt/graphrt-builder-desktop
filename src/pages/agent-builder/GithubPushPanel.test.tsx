import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import type { PushOutcome, PushPreview, PushStatus } from '@/api/projectTypes'
import { GithubPushPanel, repositoryNameFor } from './GithubPushPanel'

const api = vi.hoisted(() => ({
  githubPushStatus: vi.fn(),
  githubPushRepositories: vi.fn(),
  previewGithubPush: vi.fn(),
  runGithubPush: vi.fn(),
}))
vi.mock('@/api/projects', () => api)
const host = vi.hoisted(() => ({ studio: false }))
vi.mock('@/host', () => ({ hostCan: (capability: string) => capability === 'fileUploads' && host.studio }))

const connected: PushStatus = {
  available: true,
  problem: null,
  account: 'ana',
  owners: [
    { login: 'ana', personal: true, canCreate: true },
    { login: 'acme', personal: false, canCreate: true },
  ],
  remembered: null,
  connectUrl: null,
  canConnect: false,
}

function ready(overrides: Partial<Extract<PushPreview, { status: 'ready' }>> = {}): PushPreview {
  return {
    status: 'ready',
    repository: 'ana/report',
    fresh: true,
    private: true,
    defaultBranch: null,
    folder: null,
    changes: [
      { path: 'graphrt.yaml', change: 'added' },
      { path: 'README.md', change: 'added' },
    ],
    unchanged: 0,
    othersKept: 0,
    base: null,
    ...overrides,
  }
}

const pushed: PushOutcome = {
  status: 'pushed',
  repository: 'ana/report',
  branch: 'main',
  commitUrl: 'https://github.com/ana/report/commit/abc',
  pullRequestUrl: null,
  importAddress: 'https://github.com/ana/report',
  createdRepository: true,
  changed: 2,
}

beforeEach(() => {
  host.studio = false
  for (const mock of Object.values(api)) mock.mockReset()
  api.githubPushRepositories.mockResolvedValue({
    repositories: [{ fullName: 'acme/ops', private: true, defaultBranch: 'main', canPush: true }],
    problem: null,
  })
})

describe('repositoryNameFor', () => {
  it('makes a GitHub-friendly name from the agent name', () => {
    expect(repositoryNameFor('CRM monthly report (Aurora)')).toBe('crm-monthly-report-aurora')
    expect(repositoryNameFor('日本語')).toBe('graphrt-agent')
  })
})

describe('GithubPushPanel', () => {
  it('makes a private repository by default and says where the project can be imported from', async () => {
    api.githubPushStatus.mockResolvedValue(connected)
    api.previewGithubPush.mockResolvedValue(ready())
    api.runGithubPush.mockResolvedValue(pushed)
    render(<GithubPushPanel agentId="a1" agentName="Report" onClose={vi.fn()} />)

    expect(await screen.findByText('Signed in to GitHub as ana')).toBeInTheDocument()
    expect(screen.getByRole('checkbox', { name: 'Keep it private (recommended)' })).toBeChecked()
    expect(screen.getByLabelText('Repository name')).toHaveValue('report')
    // The same warning as Export.
    expect(screen.getByText('The SQL may name your clients. No example data is included.')).toBeInTheDocument()

    fireEvent.click(screen.getByRole('button', { name: 'Next' }))
    await screen.findByText('A new private repository will be made with 2 files.')
    expect(api.previewGithubPush).toHaveBeenCalledWith('a1', {
      destination: { kind: 'new', owner: 'ana', name: 'report', private: true },
      folder: '',
      mode: 'pull_request',
      confirmedBase: null,
    })
    fireEvent.click(screen.getByRole('button', { name: 'Push' }))
    expect(await screen.findByText('ana/report was made and the project is in it.')).toBeInTheDocument()
    expect(screen.getByText('https://github.com/ana/report')).toBeInTheDocument()
    expect(api.runGithubPush).toHaveBeenCalledWith('a1', expect.objectContaining({ mode: 'default_branch' }))
  })

  it('opens on the review of the remembered repository, and a pull request is the default', async () => {
    api.githubPushStatus.mockResolvedValue({
      ...connected,
      remembered: { repository: 'acme/ops', folder: 'reports', private: true, pushedAt: '2026-12-01T00:00:00Z' },
    })
    api.previewGithubPush.mockResolvedValue(
      ready({
        repository: 'acme/ops',
        fresh: false,
        defaultBranch: 'main',
        folder: 'reports',
        changes: [{ path: 'metrics/a.sql', change: 'changed' }],
        unchanged: 3,
        othersKept: 2,
        base: 'sha1',
      }),
    )
    api.runGithubPush.mockResolvedValue({ ...pushed, repository: 'acme/ops', branch: 'graphrt-report-1', pullRequestUrl: 'https://github.com/acme/ops/pull/4', createdRepository: false })
    render(<GithubPushPanel agentId="a1" agentName="Report" onClose={vi.fn()} />)

    expect(await screen.findByText('Push to acme/ops')).toBeInTheDocument()
    expect(screen.getByText('metrics/a.sql')).toBeInTheDocument()
    expect(screen.getByText('2 other files in the repository will not be touched.')).toBeInTheDocument()
    expect(api.previewGithubPush).toHaveBeenCalledWith('a1', {
      destination: { kind: 'existing', repository: 'acme/ops' },
      folder: 'reports',
      mode: 'pull_request',
      confirmedBase: null,
    })
    fireEvent.click(screen.getByRole('button', { name: 'Push and open a pull request' }))
    expect(await screen.findByText(/A pull request is open in acme\/ops\./)).toBeInTheDocument()
    expect(screen.getByRole('link', { name: 'Open the pull request' })).toHaveAttribute('href', 'https://github.com/acme/ops/pull/4')
    expect(api.runGithubPush).toHaveBeenCalledWith(
      'a1',
      expect.objectContaining({ mode: 'pull_request', destination: { kind: 'existing', repository: 'acme/ops' } }),
    )
  })

  it('pushes to the default branch only after the person confirmed the changes shown', async () => {
    api.githubPushStatus.mockResolvedValue({
      ...connected,
      remembered: { repository: 'acme/ops', folder: null, private: true, pushedAt: '2026-12-01T00:00:00Z' },
    })
    api.previewGithubPush.mockResolvedValue(
      ready({ repository: 'acme/ops', fresh: false, defaultBranch: 'main', changes: [{ path: 'a.sql', change: 'changed' }], base: 'sha9' }),
    )
    api.runGithubPush.mockResolvedValue({ ...pushed, createdRepository: false, repository: 'acme/ops' })
    render(<GithubPushPanel agentId="a1" agentName="Report" onClose={vi.fn()} />)

    await screen.findByText('Push to acme/ops')
    fireEvent.click(screen.getByRole('radio', { name: /Push to main now/ }))
    const push = screen.getByRole('button', { name: 'Push' })
    expect(push).toBeDisabled()
    fireEvent.click(screen.getByRole('checkbox', { name: /I have seen the changes above/ }))
    expect(push).toBeEnabled()
    fireEvent.click(push)
    await waitFor(() =>
      expect(api.runGithubPush).toHaveBeenCalledWith('a1', expect.objectContaining({ mode: 'default_branch', confirmedBase: 'sha9' })),
    )
  })

  it('shows what changed again when the branch moved, instead of overwriting', async () => {
    api.githubPushStatus.mockResolvedValue({
      ...connected,
      remembered: { repository: 'acme/ops', folder: null, private: true, pushedAt: '2026-12-01T00:00:00Z' },
    })
    api.previewGithubPush.mockResolvedValue(ready({ repository: 'acme/ops', fresh: false, defaultBranch: 'main', changes: [{ path: 'a.sql', change: 'changed' }], base: 'old' }))
    api.runGithubPush.mockResolvedValue({ status: 'failed', reason: 'changed', detail: null })
    render(<GithubPushPanel agentId="a1" agentName="Report" onClose={vi.fn()} />)

    await screen.findByText('Push to acme/ops')
    fireEvent.click(screen.getByRole('button', { name: 'Push and open a pull request' }))
    expect(await screen.findByRole('alert')).toHaveTextContent('The repository changed while you were looking.')
    expect(api.previewGithubPush).toHaveBeenCalledTimes(2)
    expect(screen.getByText('Push to acme/ops')).toBeInTheDocument()
  })

  it('explains what to do when this computer has no GitHub sign-in, without asking for a token', async () => {
    api.githubPushStatus.mockResolvedValue({ ...connected, available: false, problem: 'sign_in_needed', account: null, owners: [] })
    render(<GithubPushPanel agentId="a1" agentName="Report" onClose={vi.fn()} />)
    expect(await screen.findByText('GitHub is not connected yet')).toBeInTheDocument()
    expect(screen.getByText(/gh auth login/)).toBeInTheDocument()
    expect(screen.getByText(/never asks for your password or a token/)).toBeInTheDocument()
    expect(screen.queryByRole('textbox')).not.toBeInTheDocument()
    api.githubPushStatus.mockResolvedValue(connected)
    fireEvent.click(screen.getByRole('button', { name: 'Try again' }))
    expect(await screen.findByText('Signed in to GitHub as ana')).toBeInTheDocument()
  })

  it('in Studio sends an owner to connect GitHub and tells others to ask one', async () => {
    host.studio = true
    api.githubPushStatus.mockResolvedValue({
      ...connected,
      available: false,
      problem: 'sign_in_needed',
      owners: [],
      connectUrl: '/auth/github/connect',
      canConnect: true,
    })
    const { unmount } = render(<GithubPushPanel agentId="a1" agentName="Report" onClose={vi.fn()} />)
    expect(await screen.findByRole('button', { name: 'Connect GitHub' })).toBeInTheDocument()
    expect(screen.getByText(/Connect GitHub for your team/)).toBeInTheDocument()
    unmount()
    api.githubPushStatus.mockResolvedValue({ ...connected, available: false, problem: 'no_write_access', owners: [] })
    render(<GithubPushPanel agentId="a1" agentName="Report" onClose={vi.fn()} />)
    expect(await screen.findByText(/connected for reading only/)).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Connect GitHub' })).not.toBeInTheDocument()
  })

  it('names a failed preview in words and stays on the choice', async () => {
    api.githubPushStatus.mockResolvedValue(connected)
    api.previewGithubPush.mockResolvedValue({ status: 'failed', reason: 'name_taken', detail: 'name already exists' })
    render(<GithubPushPanel agentId="a1" agentName="Report" onClose={vi.fn()} />)
    await screen.findByText('Signed in to GitHub as ana')
    fireEvent.click(screen.getByRole('button', { name: 'Next' }))
    expect(await screen.findByRole('alert')).toHaveTextContent('You already have a repository with that name.')
    expect(screen.getByText('GitHub said: name already exists')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Next' })).toBeInTheDocument()
  })
})
