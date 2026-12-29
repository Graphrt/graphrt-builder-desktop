import { fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { BackendError } from '@/api/client'
import { resetSampleKnowledge, sampleKnowledgeBackend } from '@/api/sampleBackend/knowledge'
import { setHostKindForTests, webHost } from '@/host'
import { routePaths } from '@/routes'
import { dropBrowserFiles } from '@/test/fileDropTestUtils'
import { KnowledgePage, nameForNewKnowledgeBase } from '../KnowledgePage'

function renderKnowledge() {
  return render(
    <MemoryRouter>
      <KnowledgePage />
    </MemoryRouter>,
  )
}

async function openAddKnowledge() {
  fireEvent.click(await screen.findByRole('button', { name: 'Add knowledge' }))
  return screen.findByRole('dialog', { name: 'Add knowledge' })
}

describe('KnowledgePage', () => {
  beforeEach(() => {
    resetSampleKnowledge()
  })

  afterEach(() => {
    setHostKindForTests(null)
    vi.restoreAllMocks()
  })

  it('says the knowledge is stored on this computer in the desktop app', async () => {
    renderKnowledge()
    expect(await screen.findByText(/It is stored on this computer\. With an OpenAI or Azure OpenAI embedding model, the text and the questions are sent there/)).toBeInTheDocument()
  })

  it("says the knowledge is stored in the team's Studio on Graphrt Studio, not on this computer", async () => {
    setHostKindForTests('web')
    vi.spyOn(webHost, 'invoke').mockRejectedValue(new Error('no team server in this test'))
    vi.spyOn(webHost, 'listen').mockResolvedValue(() => {})
    renderKnowledge()
    expect(await screen.findByText(/stored in your team's Studio, on a server Graphrt runs for your team/)).toBeInTheDocument()
    expect(screen.queryByText(/on this computer/)).not.toBeInTheDocument()
  })

  it('shows loading, then the knowledge bases linking to their detail', async () => {
    renderKnowledge()
    expect(screen.getByRole('heading', { level: 1, name: 'Knowledge' })).toBeInTheDocument()
    expect(screen.getByText('Loading knowledge…')).toBeInTheDocument()
    expect(await screen.findByRole('link', { name: /Catering menu and prices/ })).toHaveAttribute('href', routePaths.knowledgeDetail)
    expect(screen.getByText('Syncing 64%')).toBeInTheDocument()
    expect(screen.getByText('412 passages')).toBeInTheDocument()
    expect(screen.getByText('Used by Catering assistant, Maps leads to WhatsApp')).toBeInTheDocument()
    expect(screen.queryByText('Loading knowledge…')).not.toBeInTheDocument()
  })

  it('searches every knowledge base as you type', async () => {
    renderKnowledge()
    const searchBox = await screen.findByRole('searchbox', { name: 'Search knowledge' })
    fireEvent.change(searchBox, { target: { value: 'minimum order for free delivery' } })
    expect(await screen.findByText('0.91')).toBeInTheDocument()
    expect(screen.getByText('0.74')).toBeInTheDocument()
    expect(screen.getByText('Menu November.pdf · page 11 · Catering menu and prices')).toBeInTheDocument()
    fireEvent.change(searchBox, { target: { value: 'opening hours' } })
    expect(await screen.findByText('Nothing in your knowledge matches this yet')).toBeInTheDocument()
  })

  it('creates a knowledge base from picked files and starts indexing them', async () => {
    const createSpy = vi.spyOn(sampleKnowledgeBackend, 'createKnowledgeBase')
    const addSourceSpy = vi.spyOn(sampleKnowledgeBackend, 'addKnowledgeSource')
    renderKnowledge()
    await screen.findByRole('link', { name: /Catering menu and prices/ })
    const pickedFile = new File(['menu'], 'Menu December.pdf', { type: 'application/pdf' })
    fireEvent.change(screen.getByLabelText('Choose files for a new knowledge base'), { target: { files: [pickedFile] } })

    const newCard = await screen.findByRole('link', { name: /Menu December\.pdf/ })
    expect(createSpy).toHaveBeenCalledWith('Menu December.pdf', '')
    expect(addSourceSpy).toHaveBeenCalledWith(expect.stringMatching(/^kb_sample_/), 'file', 'Menu December.pdf')
    expect(await within(newCard).findByText(/Syncing|Up to date/)).toBeInTheDocument()
  })

  it('creates a knowledge base from files dropped on the drop zone', async () => {
    const addSourceSpy = vi.spyOn(sampleKnowledgeBackend, 'addKnowledgeSource')
    renderKnowledge()
    await screen.findByRole('link', { name: /Catering menu and prices/ })
    await openAddKnowledge()
    const dropZone = within(screen.getByRole('dialog')).getByRole('group', { name: 'Drop files or a folder' })
    expect(dropZone).toHaveTextContent('Drag files or a folder here or')
    dropBrowserFiles(dropZone, [new File(['menu'], 'Price list.xlsx')])
    expect(await screen.findByRole('link', { name: /Price list\.xlsx/ })).toBeInTheDocument()
    expect(addSourceSpy).toHaveBeenCalledWith(expect.any(String), 'file', 'Price list.xlsx')
  })

  it('starts a knowledge base from a link pasted on the drop zone', async () => {
    const addSourceSpy = vi.spyOn(sampleKnowledgeBackend, 'addKnowledgeSource')
    renderKnowledge()
    await screen.findByRole('link', { name: /Catering menu and prices/ })
    await openAddKnowledge()
    fireEvent.paste(screen.getByRole('button', { name: 'Choose files…' }), { clipboardData: { getData: () => 'https://example.com/faq' } })
    expect(await screen.findByRole('link', { name: /example\.com/ })).toBeInTheDocument()
    expect(addSourceSpy).toHaveBeenCalledWith(expect.any(String), 'url', 'https://example.com/faq')
  })

  it('starts a knowledge base from a website link', async () => {
    const addSourceSpy = vi.spyOn(sampleKnowledgeBackend, 'addKnowledgeSource')
    renderKnowledge()
    await screen.findByRole('link', { name: /Catering menu and prices/ })
    await openAddKnowledge()
    fireEvent.change(screen.getByLabelText('Website link for a new knowledge base'), { target: { value: 'https://example.com/menu' } })
    fireEvent.click(screen.getByRole('button', { name: 'Add website' }))
    expect(await screen.findByRole('link', { name: /example\.com/ })).toBeInTheDocument()
    expect(addSourceSpy).toHaveBeenCalledWith(expect.any(String), 'url', 'https://example.com/menu')
  })

  it('starts a knowledge base from a picked folder', async () => {
    const addSourceSpy = vi.spyOn(sampleKnowledgeBackend, 'addKnowledgeSource')
    renderKnowledge()
    await screen.findByRole('link', { name: /Catering menu and prices/ })
    await openAddKnowledge()
    expect(screen.getByRole('button', { name: 'Choose a folder…' })).toBeInTheDocument()
    const folderFile = new File(['x'], 'prices.csv')
    Object.defineProperty(folderFile, 'webkitRelativePath', { value: 'Kantor/prices.csv' })
    fireEvent.change(screen.getByLabelText('Choose a folder for a new knowledge base'), { target: { files: [folderFile] } })
    expect(await screen.findByRole('link', { name: /Kantor/ })).toBeInTheDocument()
    expect(addSourceSpy).toHaveBeenCalledWith(expect.any(String), 'folder', 'Kantor')
  })

  it('explains what to paste when Add website is pressed with no link', async () => {
    renderKnowledge()
    await screen.findByRole('link', { name: /Catering menu and prices/ })
    await openAddKnowledge()
    const addWebsite = screen.getByRole('button', { name: 'Add website' })
    expect(addWebsite).toBeEnabled()
    fireEvent.click(addWebsite)
    expect(await screen.findByText('Paste a link that starts with https://')).toBeInTheDocument()
  })

  it('shows a friendly empty state and hides search until there is knowledge', async () => {
    vi.spyOn(sampleKnowledgeBackend, 'listKnowledgeBases').mockResolvedValue([])
    renderKnowledge()
    expect(await screen.findByText('No knowledge yet')).toBeInTheDocument()
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    expect(screen.queryByRole('searchbox', { name: 'Search knowledge' })).not.toBeInTheDocument()
  })

  it('shows an error when the knowledge bases cannot load', async () => {
    vi.spyOn(sampleKnowledgeBackend, 'listKnowledgeBases').mockRejectedValue(new BackendError('database', 'database error: disk full'))
    renderKnowledge()
    expect(await screen.findByText(/Could not load your knowledge: database error: disk full/)).toBeInTheDocument()
  })

  it('shows why a new knowledge base could not be created', async () => {
    vi.spyOn(sampleKnowledgeBackend, 'addKnowledgeSource').mockRejectedValue(new BackendError('invalid_input', 'invalid input: notes.bin is not a supported file type'))
    renderKnowledge()
    await screen.findByRole('link', { name: /Catering menu and prices/ })
    fireEvent.change(screen.getByLabelText('Choose files for a new knowledge base'), { target: { files: [new File(['x'], 'notes.bin')] } })
    expect(await screen.findByRole('alert')).toHaveTextContent('notes.bin is not a supported file type')
  })
})

describe('KnowledgePage add knowledge dialog', () => {
  beforeEach(() => {
    resetSampleKnowledge()
  })

  afterEach(() => {
    vi.restoreAllMocks()
  })

  it('keeps the add card out of the page until the button is pressed', async () => {
    renderKnowledge()
    await screen.findByRole('link', { name: /Catering menu and prices/ })
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Add website' })).not.toBeInTheDocument()
    const dialog = await openAddKnowledge()
    expect(within(dialog).getByRole('button', { name: 'Choose files…' })).toBeInTheDocument()
    expect(within(dialog).getByRole('button', { name: 'Choose a folder…' })).toBeInTheDocument()
    expect(within(dialog).getByRole('button', { name: 'Add website' })).toBeInTheDocument()
    expect(dialog).toHaveAttribute('aria-modal', 'true')
    expect(within(dialog).getByRole('button', { name: 'Close' })).toHaveFocus()
  })

  it('opens the same dialog from the empty state', async () => {
    vi.spyOn(sampleKnowledgeBackend, 'listKnowledgeBases').mockResolvedValue([])
    renderKnowledge()
    await screen.findByText('No knowledge yet')
    const addButtons = screen.getAllByRole('button', { name: 'Add knowledge' })
    expect(addButtons).toHaveLength(2)
    fireEvent.click(addButtons[1])
    expect(await screen.findByRole('dialog', { name: 'Add knowledge' })).toBeInTheDocument()
  })

  it('closes with Escape, the close button and a click on the backdrop, and gives focus back', async () => {
    renderKnowledge()
    await screen.findByRole('link', { name: /Catering menu and prices/ })
    const opener = screen.getByRole('button', { name: 'Add knowledge' })
    opener.focus()
    await openAddKnowledge()
    fireEvent.keyDown(document, { key: 'Escape' })
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    expect(opener).toHaveFocus()

    await openAddKnowledge()
    fireEvent.click(screen.getByRole('button', { name: 'Close' }))
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()

    await openAddKnowledge()
    fireEvent.mouseDown(screen.getByTestId('add-knowledge-backdrop'))
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
  })

  it('stays open when a click starts inside the dialog', async () => {
    renderKnowledge()
    await screen.findByRole('link', { name: /Catering menu and prices/ })
    const dialog = await openAddKnowledge()
    fireEvent.mouseDown(dialog)
    expect(screen.getByRole('dialog')).toBeInTheDocument()
  })

  it('closes once a website is added and the new knowledge base is in the list', async () => {
    renderKnowledge()
    await screen.findByRole('link', { name: /Catering menu and prices/ })
    const dialog = await openAddKnowledge()
    fireEvent.change(within(dialog).getByLabelText('Website link for a new knowledge base'), { target: { value: 'https://example.com/menu' } })
    fireEvent.click(within(dialog).getByRole('button', { name: 'Add website' }))
    expect(await screen.findByRole('link', { name: /example\.com/ })).toBeInTheDocument()
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument())
  })

  it('stays open and shows why when adding fails', async () => {
    vi.spyOn(sampleKnowledgeBackend, 'addKnowledgeSource').mockRejectedValue(new BackendError('invalid_input', 'invalid input: notes.bin is not a supported file type'))
    renderKnowledge()
    await screen.findByRole('link', { name: /Catering menu and prices/ })
    const dialog = await openAddKnowledge()
    fireEvent.change(screen.getByLabelText('Choose files for a new knowledge base'), { target: { files: [new File(['x'], 'notes.bin')] } })
    expect(await within(dialog).findByRole('alert')).toHaveTextContent('notes.bin is not a supported file type')
    expect(screen.getAllByRole('alert')).toHaveLength(1)
    expect(screen.getByRole('dialog')).toBeInTheDocument()
  })

  it('adds files dropped on the page without opening the dialog', async () => {
    const addSourceSpy = vi.spyOn(sampleKnowledgeBackend, 'addKnowledgeSource')
    renderKnowledge()
    await screen.findByRole('link', { name: /Catering menu and prices/ })
    dropBrowserFiles(screen.getByRole('group', { name: 'Drop files or a folder' }), [new File(['menu'], 'Drop on page.xlsx')])
    expect(await screen.findByRole('link', { name: /Drop on page\.xlsx/ })).toBeInTheDocument()
    expect(addSourceSpy).toHaveBeenCalledWith(expect.any(String), 'file', 'Drop on page.xlsx')
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
  })
})

describe('nameForNewKnowledgeBase', () => {
  it('names a knowledge base after its only source', () => {
    expect(nameForNewKnowledgeBase([{ kind: 'file', location: '/Users/me/Menu.pdf' }])).toBe('Menu.pdf')
    expect(nameForNewKnowledgeBase([{ kind: 'folder', location: '/Users/me/Kantor/' }])).toBe('Kantor')
    expect(nameForNewKnowledgeBase([{ kind: 'url', location: 'https://example.com/menu' }])).toBe('example.com')
    expect(nameForNewKnowledgeBase([])).toBe('New knowledge base')
  })
})
