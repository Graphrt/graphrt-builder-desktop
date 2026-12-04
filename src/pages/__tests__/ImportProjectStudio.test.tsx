import { fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import type { GithubCloneOutcome, ProjectSummary } from '@/api/projectTypes'
import { setHostKindForTests } from '@/host'
import { ImportProjectPage } from '../ImportProjectPage'

/**
 * Import a project in Graphrt Studio: no folder to pick, so the first step is an uploaded zip or
 * a public GitHub link; what the server answers is worded for people, and the steps after it
 * are the desktop app's.
 */

const calls: Array<{ command: string; args: Record<string, unknown> }> = []
const uploads: File[] = []
let outcome: GithubCloneOutcome | Promise<GithubCloneOutcome>
let uploadFails = false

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
        case 'unpack_project_zip':
        case 'download_github_project':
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

function renderPage() {
  return render(
    <MemoryRouter>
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
})
