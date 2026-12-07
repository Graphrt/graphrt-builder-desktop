import { beforeEach, describe, expect, it, vi } from 'vitest'

const host = vi.hoisted(() => ({
  canUpload: false,
  inDownloads: vi.fn(async (name: string) => `/downloads/${name}`),
  save: vi.fn(),
  download: vi.fn(),
}))
const backend = vi.hoisted(() => ({ callBackend: vi.fn() }))

vi.mock('@/host', () => ({
  hostCan: (capability: string) => capability === 'fileUploads' && host.canUpload,
  getHost: () => ({
    paths: { inDownloads: host.inDownloads },
    dialogs: { save: host.save },
    files: { download: host.download },
  }),
}))
vi.mock('../client', () => ({ callBackend: backend.callBackend, hasRealBackend: () => true }))

import { exportAgentProject, zipFileName } from '../projects'

beforeEach(() => {
  host.canUpload = false
  host.save.mockReset()
  host.download.mockReset()
  backend.callBackend.mockReset()
})

describe('zipFileName', () => {
  it('makes a plain file name from the agent name', () => {
    expect(zipFileName('CRM monthly report (Aurora)')).toBe('crm-monthly-report-aurora.zip')
    expect(zipFileName('  Laporan Bulanan! ')).toBe('laporan-bulanan.zip')
    expect(zipFileName('日本語')).toBe('agent.zip')
    expect(zipFileName('../../etc/passwd')).toBe('etc-passwd.zip')
  })
})

describe('exportAgentProject', () => {
  it('asks where to save on the desktop and writes there', async () => {
    host.save.mockResolvedValue('/home/ana/chosen.zip')
    backend.callBackend.mockResolvedValue('/home/ana/chosen.zip')
    expect(await exportAgentProject('a1', 'My report', 'Save')).toBe('/home/ana/chosen.zip')
    expect(host.save).toHaveBeenCalledWith({
      title: 'Save',
      defaultPath: '/downloads/my-report.zip',
      filters: [{ name: 'Zip', extensions: ['zip'] }],
    })
    expect(backend.callBackend).toHaveBeenCalledWith('export_agent_project', { agentId: 'a1', path: '/home/ana/chosen.zip' })
    expect(host.download).not.toHaveBeenCalled()
  })

  it('does nothing when the dialog is closed', async () => {
    host.save.mockResolvedValue(null)
    expect(await exportAgentProject('a1', 'My report', 'Save')).toBeNull()
    expect(backend.callBackend).not.toHaveBeenCalled()
  })

  it('in Studio writes to the session download folder and lets the browser download it', async () => {
    host.canUpload = true
    backend.callBackend.mockResolvedValue('/session/downloads/my-report.zip')
    expect(await exportAgentProject('a1', 'My report', 'Save')).toBe('/session/downloads/my-report.zip')
    expect(host.save).not.toHaveBeenCalled()
    expect(backend.callBackend).toHaveBeenCalledWith('export_agent_project', { agentId: 'a1', path: '/downloads/my-report.zip' })
    expect(host.download).toHaveBeenCalledWith('/session/downloads/my-report.zip')
  })
})

describe('Push to GitHub commands', () => {
  it('asks the host for the status, the list, the preview and the push by the same names in both hosts', async () => {
    backend.callBackend.mockResolvedValue(null)
    const { githubPushStatus, githubPushRepositories, previewGithubPush, runGithubPush } = await import('../projects')
    const request = {
      destination: { kind: 'existing' as const, repository: 'acme/ops' },
      folder: '',
      mode: 'pull_request' as const,
      confirmedBase: null,
    }
    await githubPushStatus('a1')
    await githubPushRepositories()
    await previewGithubPush('a1', request)
    await runGithubPush('a1', request)
    expect(backend.callBackend.mock.calls).toEqual([
      ['github_push_status', { agentId: 'a1' }],
      ['github_push_repositories'],
      ['github_push_preview', { agentId: 'a1', request }],
      ['github_push_run', { agentId: 'a1', request }],
    ])
  })
})
