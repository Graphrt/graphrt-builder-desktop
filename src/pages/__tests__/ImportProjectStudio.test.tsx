import { fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import type { GithubAppRepositories, GithubAppStatus, GithubCloneOutcome, ProjectSummary } from '@/api/projectTypes'
import { setHostKindForTests } from '@/host'
import { ImportProjectPage } from '../ImportProjectPage'
import { chooseOption, optionLabels } from '@/test/selectUtils'
import userEvent from '@testing-library/user-event'

/**
 * Import a project in Graphrt Studio: no folder to pick, so the first step is an uploaded zip or
 * a public GitHub link; what the server answers is worded for people, and the steps after it
 * are the desktop app's.
 */

const calls: Array<{ command: string; args: Record<string, unknown> }> = []
const uploads: File[] = []
let outcome: GithubCloneOutcome | Promise<GithubCloneOutcome>
let uploadFails = false
/** What the server answers for `github_app_status` (null: it does not know the command). */
let appStatus: GithubAppStatus | null = null
let appRepositories: GithubAppRepositories = { repositories: [], truncated: false }

function summaryFor(folder: string): ProjectSummary {
  const main = { file: 'workflows/daily.yaml', name: 'Daily sales report', description: null }
  return {
    folder,
    folderName: 'corner-shop',
    configFile: 'graphrt.yaml',
    mainChoices: [main],
    main,
    subWorkflows: [],
    promptFiles: [],
    plugins: [],
    neededPlugins: [],
    credentials: [],
    envFile: null,
    modelOverride: null,
    unusedSettings: [],
    problems: [],
  }
}

vi.mock('@/api/client', async (importOriginal) => {
  const original = await importOriginal<typeof import('@/api/client')>()
  return {
    ...original,
    hasRealBackend: () => true,
    callBackend: async (command: string, args: Record<string, unknown> = {}) => {
      calls.push({ command, args })
      switch (command) {
        case 'github_app_status':
          return appStatus
        case 'github_app_repositories':
          return appRepositories
        case 'github_app_disconnect':
          appStatus = appStatus && { ...appStatus, installations: [] }
          return null
        case 'unpack_project_zip':
        case 'download_github_project':
        case 'download_github_app_project':
          return outcome
        case 'inspect_project_folder':
          return summaryFor(String(args.folder))
        case 'discard_github_project':
          return 'removed'
        case 'import_project':
          return { id: 'agent-1', name: 'Daily sales report' }
        default:
          return command.startsWith('list_') ? [] : null
      }
    },
  }
})

vi.mock('@/api/fileDrop', async (importOriginal) => {
  const original = await importOriginal<typeof import('@/api/fileDrop')>()
  return {
    ...original,
    pathsOfPageFiles: async (files: readonly File[]) => {
      if (uploadFails) throw { code: 'invalid_input', message: 'File too large' }
      uploads.push(...files)
      return files.map((file) => `uploads/abc/${file.name}`)
    },
  }
})

const UNPACKED = '/data/projects/uploaded/corner-shop-1'

/** Studio's event stream: nothing happens on it in these tests. */
class QuietEventSource {
  addEventListener(): void {}
  removeEventListener(): void {}
  close(): void {}
}

beforeEach(() => {
  vi.stubGlobal('EventSource', QuietEventSource)
  calls.length = 0
  uploads.length = 0
  uploadFails = false
  appStatus = null
  appRepositories = { repositories: [], truncated: false }
  outcome = { status: 'cloned', folder: UNPACKED, repository: 'corner-shop.zip', branch: null }
  setHostKindForTests('web')
})

afterEach(() => {
  setHostKindForTests(null)
  vi.unstubAllGlobals()
})

/** The calls about the import (the page shell makes its own, for the sidebar). */
function importCalls() {
  return calls.filter((call) => /project|zip/.test(call.command))
}

function renderPage(path = '/') {
  return render(
    <MemoryRouter initialEntries={[path]}>
      <ImportProjectPage />
    </MemoryRouter>,
  )
}

function zipInput(): HTMLInputElement {
  return screen.getByLabelText('Project zip file') as HTMLInputElement
}

function chooseZip(file: File) {
  fireEvent.change(zipInput(), { target: { files: [file] } })
}

describe('Import in Graphrt Studio', () => {
  it('offers two tabs, Upload zip and From GitHub, and no folder picker', () => {
    renderPage()
    const tabs = screen.getAllByRole('tab')
    expect(tabs.map((tab) => tab.textContent)).toEqual(['Upload zip', 'From GitHub'])
    expect(screen.getByRole('tab', { name: 'Upload zip' })).toHaveAttribute('aria-selected', 'true')
    expect(screen.queryByRole('button', { name: 'Choose folder…' })).not.toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Choose zip…' })).toBeEnabled()
    expect(screen.getByText(/as a zip file or a public GitHub link/)).toBeInTheDocument()
    expect(screen.queryByText(/desktop app/)).not.toBeInTheDocument()
  })

  it('uploads the zip, has the server unpack it and shows Check with where it came from', async () => {
    renderPage()
    chooseZip(new File(['PK'], 'corner-shop.zip', { type: 'application/zip' }))

    expect(await screen.findByRole('heading', { name: 'corner-shop.zip' })).toBeInTheDocument()
    expect(screen.getByText('From zip: corner-shop.zip')).toBeInTheDocument()
    expect(screen.getByText(/team server keeps its own copy/)).toBeInTheDocument()
    expect(uploads.map((file) => file.name)).toEqual(['corner-shop.zip'])
    expect(calls.find((call) => call.command === 'unpack_project_zip')?.args).toEqual({ path: 'uploads/abc/corner-shop.zip' })
    expect(calls.find((call) => call.command === 'inspect_project_folder')?.args.folder).toBe(UNPACKED)
  })

  it('imports the checked project as an agent and says the server keeps the copy', async () => {
    renderPage()
    chooseZip(new File(['PK'], 'corner-shop.zip'))
    fireEvent.click(await screen.findByRole('button', { name: 'Import project' }))

    expect(await screen.findByText(/runs on the copy the team server keeps/)).toBeInTheDocument()
    expect(calls.find((call) => call.command === 'import_project')?.args).toEqual({ folder: UNPACKED, main: 'workflows/daily.yaml' })
    // The agent owns the copy now: leaving the page gives nothing back.
    expect(calls.some((call) => call.command === 'discard_github_project')).toBe(false)
  })

  it('refuses a file that is not a zip, or is over 100 MB, before sending anything', () => {
    renderPage()
    chooseZip(new File(['x'], 'notes.txt'))
    expect(screen.getByText('This is not a zip file')).toBeInTheDocument()

    const huge = new File(['x'], 'big.zip')
    Object.defineProperty(huge, 'size', { value: 101 * 1024 * 1024 })
    chooseZip(huge)
    expect(screen.getByText('This zip is too large')).toBeInTheDocument()
    expect(uploads).toEqual([])
    expect(importCalls()).toEqual([])
  })

  it.each([
    ['archive_unsafe', 'This zip cannot be used', /nothing was unpacked/],
    ['archive_invalid', 'This is not a readable zip file', /damaged or is not a zip/],
    ['archive_too_large', 'This project is too large', /100 MB zipped/],
    ['no_project', 'No Graphrt project in this repository', /no graphrt.yaml/],
  ] as const)('words a %s answer of the server for people', async (reason, title, hint) => {
    outcome = { status: 'failed', reason, detail: null }
    renderPage()
    chooseZip(new File(['PK'], 'corner-shop.zip'))
    expect(await screen.findByText(title)).toBeInTheDocument()
    expect(screen.getByText(hint)).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Choose zip…' })).toBeEnabled()
  })

  it('shows a failed upload in plain words', async () => {
    uploadFails = true
    renderPage()
    chooseZip(new File(['PK'], 'corner-shop.zip'))
    expect(await screen.findByText('The zip could not be sent')).toBeInTheDocument()
    expect(screen.getByText(/File too large/)).toBeInTheDocument()
  })

  it('downloads a public GitHub repository through the web command and says only public ones work', async () => {
    outcome = { status: 'cloned', folder: UNPACKED, repository: 'acme/shop', branch: null }
    renderPage()
    fireEvent.click(screen.getByRole('tab', { name: 'From GitHub' }))
    expect(screen.getByText(/Public repositories only/)).toBeInTheDocument()
    expect(screen.queryByText(/GitHub CLI/)).not.toBeInTheDocument()
    fireEvent.change(screen.getByRole('textbox', { name: 'GitHub repository' }), { target: { value: 'https://github.com/acme/shop' } })
    fireEvent.click(screen.getByRole('button', { name: 'Get the project' }))

    expect(await screen.findByRole('heading', { name: 'acme/shop' })).toBeInTheDocument()
    expect(calls.find((call) => call.command === 'download_github_project')?.args).toEqual({
      repository: 'https://github.com/acme/shop',
      branch: null,
      subfolder: null,
    })
    expect(calls.some((call) => call.command === 'clone_github_project')).toBe(false)
  })

  it('does not send a link that is not GitHub, and words a private repository without a token', async () => {
    renderPage()
    fireEvent.click(screen.getByRole('tab', { name: 'From GitHub' }))
    const repository = screen.getByRole('textbox', { name: 'GitHub repository' })
    for (const link of ['https://gitlab.com/acme/shop', 'https://evil.example/github.com/acme/shop', 'file:///etc/passwd', 'http://169.254.169.254/latest']) {
      fireEvent.change(repository, { target: { value: link } })
      fireEvent.click(screen.getByRole('button', { name: 'Get the project' }))
      expect(await screen.findByText(/Enter a GitHub repository, like/)).toBeInTheDocument()
    }
    expect(importCalls()).toEqual([])

    outcome = { status: 'failed', reason: 'not_found', detail: null }
    fireEvent.change(repository, { target: { value: 'acme/private-shop' } })
    fireEvent.click(screen.getByRole('button', { name: 'Get the project' }))
    const message = await screen.findByText(/Studio can only open public repositories/)
    expect(message).toHaveTextContent('use Upload zip')
    expect(within(message.closest('[role]') ?? document.body).queryByText(/token/i)).not.toBeInTheDocument()
    await waitFor(() => expect(screen.getByRole('button', { name: 'Get the project' })).toBeEnabled())
  })

  describe('private repositories through the Graphrt GitHub App', () => {
    const installation = { id: 7, account: 'acme', repositorySelection: 'selected' as const, manageUrl: 'https://github.com/settings/installations/7' }
    const connectable: GithubAppStatus = { available: true, canConnect: true, connectUrl: '/auth/github/connect', installations: [] }

    function openGithub() {
      renderPage()
      fireEvent.click(screen.getByRole('tab', { name: 'From GitHub' }))
    }

    it('offers nothing new when the server has no GitHub App', async () => {
      openGithub()
      await screen.findByText(/Public repositories only/)
      expect(screen.queryByRole('radiogroup')).not.toBeInTheDocument()
      expect(screen.getByRole('button', { name: 'Upload a zip instead' })).toBeInTheDocument()
    })

    it('explains what connecting means and sends an owner to GitHub, never asking for a token', async () => {
      appStatus = connectable
      const assign = vi.fn()
      vi.stubGlobal('location', { ...window.location, assign })
      openGithub()
      fireEvent.click(await screen.findByRole('radio', { name: /Private repository/ }))
      expect(screen.getByText(/never type a password or a token/)).toBeInTheDocument()
      expect(screen.getByText(/Read-only/)).toBeInTheDocument()
      expect(screen.queryByRole('textbox', { name: /token|password/i })).not.toBeInTheDocument()
      fireEvent.click(screen.getByRole('button', { name: 'Connect GitHub' }))
      expect(assign).toHaveBeenCalledWith('/auth/github/connect')
    })

    it('tells someone who is not an owner to ask an owner', async () => {
      appStatus = { ...connectable, canConnect: false }
      openGithub()
      fireEvent.click(await screen.findByRole('radio', { name: /Private repository/ }))
      expect(screen.getByText(/Only a team owner can connect GitHub/)).toBeInTheDocument()
      expect(screen.queryByRole('button', { name: 'Connect GitHub' })).not.toBeInTheDocument()
    })

    it('lists the shared repositories, imports the chosen one and words a repository that is not shared', async () => {
      appStatus = { ...connectable, installations: [installation] }
      appRepositories = {
        repositories: [
          { fullName: 'acme/corner-shop', private: true, defaultBranch: 'main' },
          { fullName: 'acme/site', private: false, defaultBranch: 'main' },
        ],
        truncated: false,
      }
      openGithub()
      fireEvent.click(await screen.findByRole('radio', { name: /Private repository/ }))
      expect(await screen.findByText('Connected to GitHub: acme')).toBeInTheDocument()
      const choose = await screen.findByRole('combobox', { name: 'Repository' })
      expect(await optionLabels(userEvent.setup(), choose)).toContain('acme/corner-shop (private)')
      expect(screen.getByRole('button', { name: 'Get the project' })).toBeDisabled()

      outcome = { status: 'failed', reason: 'not_found', detail: null }
      await chooseOption(choose, 'acme/corner-shop')
      fireEvent.click(screen.getByRole('button', { name: 'Get the project' }))
      expect(await screen.findByText('This repository is not shared with Graphrt')).toBeInTheDocument()
      expect(calls.find((call) => call.command === 'download_github_app_project')?.args).toEqual({ repository: 'acme/corner-shop', branch: null, subfolder: null })
      expect(calls.some((call) => call.command === 'download_github_project')).toBe(false)

      outcome = { status: 'cloned', folder: UNPACKED, repository: 'acme/corner-shop', branch: null }
      await waitFor(() => expect(screen.getByRole('button', { name: 'Get the project' })).toBeEnabled())
      fireEvent.click(screen.getByRole('button', { name: 'Get the project' }))
      expect(await screen.findByRole('heading', { name: 'acme/corner-shop' })).toBeInTheDocument()
    })

    it('lets an owner disconnect, and shows the connect card again', async () => {
      appStatus = { ...connectable, installations: [installation] }
      openGithub()
      fireEvent.click(await screen.findByRole('radio', { name: /Private repository/ }))
      fireEvent.click(await screen.findByRole('button', { name: 'Disconnect' }))
      expect(await screen.findByRole('button', { name: 'Connect GitHub' })).toBeInTheDocument()
    })

    it('opens on the GitHub tab, private, when the person comes back from connecting', async () => {
      appStatus = { ...connectable, installations: [installation] }
      appRepositories = { repositories: [{ fullName: 'acme/corner-shop', private: true, defaultBranch: 'main' }], truncated: false }
      renderPage('/new/import?github=connected')
      expect(await screen.findByText('GitHub is connected. Choose the repository to import.')).toBeInTheDocument()
      expect(await screen.findByRole('combobox', { name: 'Repository' })).toBeInTheDocument()
    })

    it('says so when connecting did not finish', async () => {
      appStatus = connectable
      renderPage('/new/import?github=cancelled')
      expect(await screen.findByText('GitHub was not connected')).toBeInTheDocument()
    })
  })
})
