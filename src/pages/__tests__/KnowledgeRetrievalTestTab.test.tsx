import { fireEvent, render, screen, within } from '@testing-library/react'
import { MemoryRouter, Route, Routes } from 'react-router-dom'
import { resetSampleKnowledge, sampleKnowledgeBackend } from '@/api/sampleBackend/knowledge'
import type { RetrievalPreview } from '@/api/knowledgeTypes'
import { knowledgeDetailPattern, routePaths } from '@/routes'
import { KnowledgeDetailPage } from '../KnowledgeDetailPage'

function renderRetrievalTab() {
  return render(
    <MemoryRouter initialEntries={[`${routePaths.knowledgeDetail}?view=retrieval`]}>
      <Routes>
        <Route path={knowledgeDetailPattern} element={<KnowledgeDetailPage />} />
      </Routes>
    </MemoryRouter>,
  )
}

async function ask(question: string) {
  fireEvent.change(await screen.findByRole('searchbox', { name: 'Question' }), { target: { value: question } })
  fireEvent.click(screen.getByRole('button', { name: 'Search' }))
}

function preview(fields: Partial<RetrievalPreview>): RetrievalPreview {
  return {
    knowledgeBaseId: 'menu-and-prices',
    query: 'q',
    mode: 'hybrid',
    weights: { vector: 70, keyword: 30 },
    fallback: null,
    topK: 4,
    agentTopK: 4,
    minScore: 0.55,
    needsReindex: false,
    passageCount: 412,
    passages: [],
    ...fields,
  }
}

describe('Knowledge "Test retrieval" tab', () => {
  beforeEach(() => {
    resetSampleKnowledge()
  })

  afterEach(() => {
    vi.restoreAllMocks()
  })

  it('opens from the tab bar', async () => {
    render(
      <MemoryRouter initialEntries={[routePaths.knowledgeDetail]}>
        <Routes>
          <Route path={knowledgeDetailPattern} element={<KnowledgeDetailPage />} />
        </Routes>
      </MemoryRouter>,
    )
    fireEvent.click(await screen.findByRole('tab', { name: 'Test retrieval' }))
    expect(screen.getByRole('tab', { name: 'Test retrieval' })).toHaveAttribute('aria-selected', 'true')
    expect(await screen.findByRole('heading', { name: 'Test retrieval' })).toBeInTheDocument()
    expect(screen.getByText('Agents get 4 · Ignore matches below 0.55')).toBeInTheDocument()
  })

  it('shows ranked passages with the mode, matched words and a link to the passage', async () => {
    const previewSpy = vi.spyOn(sampleKnowledgeBackend, 'previewKnowledgeRetrieval')
    renderRetrievalTab()
    await ask('free delivery boxes')
    const results = await screen.findByRole('region', { name: 'Retrieved passages' })
    expect(previewSpy).toHaveBeenLastCalledWith('menu-and-prices', 'free delivery boxes', null)
    expect(within(results).getByText('Hybrid search')).toBeInTheDocument()
    expect(within(results).getByText('40% meaning · 60% keywords')).toBeInTheDocument()
    const first = within(results).getAllByRole('listitem')[0]
    if (!first) throw new Error('no passage')
    expect(within(first).getByText('#1')).toBeInTheDocument()
    expect(within(first).getAllByText('delivery').length).toBeGreaterThan(0)
    expect(within(first).getByText('Given to agents')).toBeInTheDocument()
    const link = within(first).getByRole('link', { name: /Show in Indexing results/ })
    expect(link.getAttribute('href')).toMatch(/view=indexing&doc=.+&chunk=.+/)
  })

  it('uses the number of passages typed and flags those agents do not get', async () => {
    const previewSpy = vi.spyOn(sampleKnowledgeBackend, 'previewKnowledgeRetrieval')
    renderRetrievalTab()
    fireEvent.change(await screen.findByRole('spinbutton', { name: 'Passages' }), { target: { value: '6' } })
    await ask('delivery')
    await screen.findByRole('region', { name: 'Retrieved passages' })
    expect(previewSpy).toHaveBeenLastCalledWith('menu-and-prices', 'delivery', 6)
    expect(screen.getAllByText('Past “Passages per answer”').length).toBe(2)
    expect(screen.getByText(/Agents get 4 passages\. With another number/)).toBeInTheDocument()
  })

  it('says plainly when nothing matches', async () => {
    renderRetrievalTab()
    await ask('durian')
    expect(await screen.findByText('No passage matches this question. An agent would answer without this knowledge')).toBeInTheDocument()
  })

  it('says when the search fell back to keywords, the index is stale or every passage is too weak', async () => {
    const weak = {
      rank: 1,
      id: 'p1',
      score: 0.2,
      belowThreshold: true,
      beyondAgentLimit: false,
      sourceId: 'menu-november',
      documentId: 'menu-november',
      documentName: 'Menu November.pdf',
      documentNeedsReindex: true,
      heading: null,
      pages: [3],
      charStart: null,
      charEnd: null,
      chunkIndex: 2,
      text: 'Bank transfer only',
      matchedTerms: [],
    }
    vi.spyOn(sampleKnowledgeBackend, 'previewKnowledgeRetrieval').mockResolvedValue(
      preview({ mode: 'keyword', weights: { vector: 0, keyword: 100 }, fallback: 'no_key', needsReindex: true, passages: [weak] }),
    )
    const syncSpy = vi.spyOn(sampleKnowledgeBackend, 'syncKnowledgeBase')
    renderRetrievalTab()
    await ask('refund')
    expect(await screen.findByText('Keyword search')).toBeInTheDocument()
    expect(screen.getByText(/No OpenAI key in Settings/)).toBeInTheDocument()
    expect(screen.getByText('Needs indexing again')).toBeInTheDocument()
    expect(screen.getByText(/all score below “Ignore matches below” \(0\.55\)/)).toBeInTheDocument()
    expect(screen.getByText('Below the minimum score')).toBeInTheDocument()
    expect(screen.getByText('Old settings')).toBeInTheDocument()
    expect(screen.getByText('page 3')).toBeInTheDocument()
    expect(screen.getByText('Found by meaning, no word in common')).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'Index again' }))
    expect(syncSpy).toHaveBeenCalledWith('menu-and-prices')
  })

  it('shows a search failure', async () => {
    vi.spyOn(sampleKnowledgeBackend, 'previewKnowledgeRetrieval').mockRejectedValue(new Error('store is locked'))
    renderRetrievalTab()
    await ask('delivery')
    expect(await screen.findByRole('alert')).toHaveTextContent('Could not search: store is locked')
  })

  it('jumps to the passage in Indexing results', async () => {
    const chunksSpy = vi.spyOn(sampleKnowledgeBackend, 'listKnowledgeChunks')
    renderRetrievalTab()
    await ask('free delivery')
    const results = await screen.findByRole('region', { name: 'Retrieved passages' })
    const first = within(results).getAllByRole('listitem')[0]
    if (!first) throw new Error('no passage')
    fireEvent.click(within(first).getByRole('link', { name: /Show in Indexing results/ }))
    expect(await screen.findByRole('tab', { name: 'Indexing results' })).toHaveAttribute('aria-selected', 'true')
    const focused = await screen.findByRole('listitem', { current: true })
    expect(focused).toBeInTheDocument()
    expect(chunksSpy.mock.calls[0]?.[5]).toMatch(/:/)
  })
})
