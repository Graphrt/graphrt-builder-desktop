import { fireEvent, render, screen, within } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import type { GithubCloneOutcome, ProjectSummary } from '@/api/projectTypes'
import { ImportProjectPage } from '../ImportProjectPage'

/**
 * Import a project: the two ways to get the project (a folder, a GitHub repository), what each
 * step shows while it works and when something fails, and the stepper's progress.
 */

const calls: Array<{ command: string; args: Record<string, unknown> }> = []
let cloneOutcome: GithubCloneOutcome | Promise<GithubCloneOutcome>
let pickedFolder: string | null = '/home/me/corner-shop'
let inspectFails = false

function summaryFor(folder: string): ProjectSummary {
  const main = { file: 'workflows/daily.yaml', name: 'Daily sales report', description: null }
  return {
    folder,
    folderName: folder.split('/').pop() ?? folder,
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

function answerBackend(command: string, args: Record<string, unknown>): unknown {
  calls.push({ command, args })
  switch (command) {
    case 'clone_github_project':
      return cloneOutcome
    case 'inspect_project_folder':
      if (inspectFails) throw new Error('graphrt.yaml: unknown key `nme`')
      return summaryFor(String(args.folder))
    case 'discard_github_project':
      return 'removed'
    case 'import_project':
      return { id: 'agent-1', name: 'Daily sales report' }
    default:
      return command.startsWith('list_') ? [] : null
  }
}

vi.mock('@/api/client', async (importOriginal) => {
  const original = await importOriginal<typeof import('@/api/client')>()
  return {
    ...original,
    callBackend: async (command: string, args: Record<string, unknown> = {}) => answerBackend(command, args),
  }
})

vi.mock('@/api/projects', async (importOriginal) => {
  const original = await importOriginal<typeof import('@/api/projects')>()
  return { ...original, canImportProjects: () => true, pickProjectFolder: async () => pickedFolder }
})

function renderPage() {
  return render(
    <MemoryRouter>
      <ImportProjectPage />
    </MemoryRouter>,
  )
}

const COPY = '/data/projects/github/acme-shop-1'

function discarded(): unknown[] {
  return calls.filter((call) => call.command === 'discard_github_project').map((call) => call.args.folder)
}

async function copyFromGithub(repository = 'acme/shop') {
  fireEvent.click(screen.getByRole('tab', { name: 'From GitHub' }))
  fireEvent.change(screen.getByRole('textbox', { name: 'GitHub repository' }), { target: { value: repository } })
  fireEvent.click(screen.getByRole('button', { name: 'Get the project' }))
}

function currentStep(): string {
  const stepper = screen.getByRole('list', { name: 'Import steps' })
  const current = within(stepper)
    .getAllByRole('listitem')
    .find((item) => item.getAttribute('aria-current') === 'step')
  return current?.textContent ?? ''
}

beforeEach(() => {
  calls.length = 0
  pickedFolder = '/home/me/corner-shop'
  inspectFails = false
  cloneOutcome = { status: 'cloned', folder: '/data/projects/github/acme-shop-1', repository: 'acme/shop', branch: 'dev' }
})

describe('ImportProjectPage', () => {
  it('starts on step 1 with the folder way, and a chosen folder goes to Check', async () => {
    renderPage()
    expect(currentStep()).toContain('Project')
    expect(screen.getByRole('tab', { name: 'From this computer' })).toHaveAttribute('aria-selected', 'true')

    fireEvent.click(screen.getByRole('button', { name: 'Choose folder…' }))

    expect(await screen.findByRole('heading', { name: 'corner-shop' })).toBeInTheDocument()
    expect(currentStep()).toContain('Check')
    expect(within(screen.getByRole('list', { name: 'Import steps' })).getAllByRole('listitem')[0]).toHaveTextContent('Project, done')
    expect(screen.getByText('/home/me/corner-shop')).toBeInTheDocument()
    expect(calls.find((call) => call.command === 'inspect_project_folder')?.args).toEqual({ folder: '/home/me/corner-shop', main: null })
  })

  it('copies a GitHub repository, then shows Check with where it came from', async () => {
    renderPage()
    fireEvent.click(screen.getByRole('tab', { name: 'From GitHub' }))
    fireEvent.change(screen.getByRole('textbox', { name: 'GitHub repository' }), { target: { value: 'https://github.com/acme/shop/tree/dev/shops/corner' } })

    // The link fills the branch and folder.
    expect(screen.getByRole('textbox', { name: 'Branch' })).toHaveValue('dev')
    expect(screen.getByRole('textbox', { name: 'Folder in the repository' })).toHaveValue('shops/corner')

    fireEvent.click(screen.getByRole('button', { name: 'Get the project' }))

    expect(await screen.findByRole('heading', { name: 'acme/shop' })).toBeInTheDocument()
    expect(screen.getByText('From GitHub: acme/shop (dev)')).toBeInTheDocument()
    expect(screen.getByText(/import the project again/)).toBeInTheDocument()
    expect(calls.find((call) => call.command === 'clone_github_project')?.args).toEqual({
      repository: 'https://github.com/acme/shop/tree/dev/shops/corner',
      branch: 'dev',
      subfolder: 'shops/corner',
    })
    expect(calls.find((call) => call.command === 'inspect_project_folder')?.args.folder).toBe('/data/projects/github/acme-shop-1')
  })

  it('keeps the options in step with a link typed letter by letter, but never overwrites a typed option', () => {
    renderPage()
    fireEvent.click(screen.getByRole('tab', { name: 'From GitHub' }))
    const repository = screen.getByRole('textbox', { name: 'GitHub repository' })
    const link = 'https://github.com/acme/shop/tree/main/shops'
    for (let length = 1; length <= link.length; length += 1) fireEvent.change(repository, { target: { value: link.slice(0, length) } })
    expect(screen.getByRole('textbox', { name: 'Branch' })).toHaveValue('main')
    expect(screen.getByRole('textbox', { name: 'Folder in the repository' })).toHaveValue('shops')

    fireEvent.change(screen.getByRole('textbox', { name: 'Branch' }), { target: { value: 'release' } })
    fireEvent.change(repository, { target: { value: 'https://github.com/acme/shop/tree/dev/other' } })
    expect(screen.getByRole('textbox', { name: 'Branch' })).toHaveValue('release')
    expect(screen.getByRole('textbox', { name: 'Folder in the repository' })).toHaveValue('other')
  })

  it('shows what is happening while the repository is copied', async () => {
    let finish: (outcome: GithubCloneOutcome) => void = () => {}
    cloneOutcome = new Promise((resolve) => {
      finish = resolve
    })
    renderPage()
    fireEvent.click(screen.getByRole('tab', { name: 'From GitHub' }))
    fireEvent.change(screen.getByRole('textbox', { name: 'GitHub repository' }), { target: { value: 'acme/shop' } })
    fireEvent.click(screen.getByRole('button', { name: 'Get the project' }))

    expect(await screen.findByText('Copying acme/shop from GitHub…')).toBeInTheDocument()
    expect(screen.getByRole('textbox', { name: 'GitHub repository' })).toBeDisabled()
    expect(screen.getByRole('tab', { name: 'From this computer' })).toBeDisabled()

    finish({ status: 'failed', reason: 'network', detail: null })
    expect(await screen.findByText('GitHub could not be reached')).toBeInTheDocument()
    expect(screen.getByRole('textbox', { name: 'GitHub repository' })).toBeEnabled()
  })

  it('checks the address before copying and says what to type', async () => {
    renderPage()
    fireEvent.click(screen.getByRole('tab', { name: 'From GitHub' }))
    const repository = screen.getByRole('textbox', { name: 'GitHub repository' })
    fireEvent.change(repository, { target: { value: 'gitlab.com/acme/shop' } })
    fireEvent.click(screen.getByRole('button', { name: 'Get the project' }))

    expect(await screen.findByText(/Enter a GitHub repository, like/)).toBeInTheDocument()
    expect(repository).toHaveAttribute('aria-invalid', 'true')
    expect(calls.some((call) => call.command === 'clone_github_project')).toBe(false)

    fireEvent.change(repository, { target: { value: 'acme/shop' } })
    fireEvent.change(screen.getByRole('textbox', { name: 'Branch' }), { target: { value: '--upload-pack=x' } })
    fireEvent.click(screen.getByRole('button', { name: 'Get the project' }))
    expect(await screen.findByText(/This is not a branch name/)).toBeInTheDocument()
    expect(calls.some((call) => call.command === 'clone_github_project')).toBe(false)
  })

  it.each([
    ['sign_in_needed', 'This repository needs a GitHub sign-in', /gh auth login/],
    ['not_found', 'This repository was not found', /Check the address/],
    ['no_project', 'No Graphrt project in this repository', /no graphrt.yaml and no workflow file/],
    ['git_missing', 'Git is not installed on this computer', /git-scm.com/],
  ] as const)('words a %s failure for people, with git detail small', async (reason, title, hint) => {
    cloneOutcome = { status: 'failed', reason, detail: 'fatal: something git said' }
    renderPage()
    fireEvent.click(screen.getByRole('tab', { name: 'From GitHub' }))
    fireEvent.change(screen.getByRole('textbox', { name: 'GitHub repository' }), { target: { value: 'acme/shop' } })
    fireEvent.click(screen.getByRole('button', { name: 'Get the project' }))

    const alert = await screen.findByRole('alert')
    expect(within(alert).getByText(title)).toBeInTheDocument()
    expect(within(alert).getByText(hint)).toBeInTheDocument()
    expect(within(alert).getByText('fatal: something git said')).toBeInTheDocument()
    expect(currentStep()).toContain('Project')
  })

  it('Back from Check keeps the GitHub fields', async () => {
    renderPage()
    fireEvent.click(screen.getByRole('tab', { name: 'From GitHub' }))
    fireEvent.change(screen.getByRole('textbox', { name: 'GitHub repository' }), { target: { value: 'acme/shop' } })
    fireEvent.click(screen.getByRole('button', { name: 'Get the project' }))
    await screen.findByRole('heading', { name: 'acme/shop' })

    fireEvent.click(screen.getByRole('button', { name: 'Choose another project' }))

    expect(screen.getByRole('tab', { name: 'From GitHub' })).toHaveAttribute('aria-selected', 'true')
    expect(screen.getByRole('textbox', { name: 'GitHub repository' })).toHaveValue('acme/shop')
    expect(currentStep()).toContain('Project')
  })

  it('a closed folder picker changes nothing', async () => {
    pickedFolder = null
    renderPage()
    fireEvent.click(screen.getByRole('button', { name: 'Choose folder…' }))
    await Promise.resolve()
    expect(calls.some((call) => call.command === 'inspect_project_folder')).toBe(false)
    expect(currentStep()).toContain('Project')
  })

  describe('gives back a GitHub copy that was not imported', () => {
    it('when Check cannot read it', async () => {
      inspectFails = true
      renderPage()
      await copyFromGithub()
      expect(await screen.findByText(/unknown key/)).toBeInTheDocument()
      expect(discarded()).toEqual([COPY])
    })

    it('when going back to choose another project', async () => {
      renderPage()
      await copyFromGithub()
      await screen.findByRole('heading', { name: 'acme/shop' })
      expect(discarded()).toEqual([])

      fireEvent.click(screen.getByRole('button', { name: 'Choose another project' }))
      expect(discarded()).toEqual([COPY])
    })

    it('when the wizard is left, once', async () => {
      const page = renderPage()
      await copyFromGithub()
      await screen.findByRole('heading', { name: 'acme/shop' })

      page.unmount()
      expect(discarded()).toEqual([COPY])
    })

    it('never once it is an agent', async () => {
      const page = renderPage()
      await copyFromGithub()
      await screen.findByRole('heading', { name: 'acme/shop' })
      fireEvent.click(screen.getByRole('button', { name: 'Import project' }))
      expect(await screen.findByText('Test the agent')).toBeInTheDocument()

      page.unmount()
      expect(discarded()).toEqual([])
    })

    it('a local folder is never given back', async () => {
      const page = renderPage()
      fireEvent.click(screen.getByRole('button', { name: 'Choose folder…' }))
      await screen.findByRole('heading', { name: 'corner-shop' })
      fireEvent.click(screen.getByRole('button', { name: 'Choose another project' }))
      page.unmount()
      expect(discarded()).toEqual([])
    })
  })
})
