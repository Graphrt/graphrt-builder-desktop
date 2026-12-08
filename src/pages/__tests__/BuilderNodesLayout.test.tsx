import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { MemoryRouter, Route, Routes } from 'react-router-dom'
import { resetSampleAgentGraphs } from '@/api/sampleBackend/agentGraph'
import { resetSampleAgents } from '@/api/sampleBackend/agents'
import { agentPath, agentRoutePatterns } from '@/routes'
import { installReactFlowTestEnvironment } from '@/test/reactFlowTestEnvironment'
import { chatPanelWidthStorageKey } from '../agent-builder/chatPanelWidth'
import { chatRailStorageKey, readChatRailPreference, writeChatRailPreference } from '../agent-builder/useChatRailPreference'
import { BuilderPage } from '../BuilderPage'

function renderBuilderPage() {
  return render(
    <MemoryRouter initialEntries={[agentPath('builder', 'maps-leads')]}>
      <Routes>
        <Route path={agentRoutePatterns.builder} element={<BuilderPage />} />
      </Routes>
    </MemoryRouter>,
  )
}

const chatSection = () => screen.getByRole('region', { name: 'Chat' })

describe('Builder chat in the Nodes view', () => {
  beforeAll(() => installReactFlowTestEnvironment())
  beforeEach(() => {
    resetSampleAgents()
    resetSampleAgentGraphs()
    window.localStorage.clear()
  })
  afterEach(() => vi.restoreAllMocks())

  it('starts folded on a narrow window when nothing was chosen yet', async () => {
    vi.spyOn(window, 'innerWidth', 'get').mockReturnValue(1100)
    renderBuilderPage()
    fireEvent.click(await screen.findByRole('tab', { name: 'Nodes' }))
    expect(chatSection()).toHaveAttribute('data-layout', 'rail')
    vi.restoreAllMocks()
  })

  it('shares the page in Steps, narrows to 360px in Nodes and folds to a rail that is remembered', async () => {
    vi.spyOn(window, 'innerWidth', 'get').mockReturnValue(1440)
    renderBuilderPage()
    expect(chatSection()).toHaveAttribute('data-layout', 'wide')

    fireEvent.click(await screen.findByRole('tab', { name: 'Nodes' }))
    expect(chatSection()).toHaveAttribute('data-layout', 'narrow')
    expect(chatSection().className).toContain('flex-[0_0_360px]')

    fireEvent.click(screen.getByRole('button', { name: 'Hide the chat' }))
    expect(chatSection()).toHaveAttribute('data-layout', 'rail')
    expect(window.localStorage.getItem(chatRailStorageKey)).toBe('1')

    // The prompt box stays reachable from the rail.
    fireEvent.click(screen.getByRole('button', { name: 'Describe a change' }))
    expect(chatSection()).toHaveAttribute('data-layout', 'narrow')
    await waitFor(() => expect(screen.getByLabelText('Describe a change', { selector: 'textarea' })).toHaveFocus())
    expect(window.localStorage.getItem(chatRailStorageKey)).toBe('0')

    fireEvent.click(screen.getByRole('tab', { name: 'Steps' }))
    expect(chatSection()).toHaveAttribute('data-layout', 'wide')
  })

  it('starts folded in Nodes when the viewer folded it before', async () => {
    writeChatRailPreference(true)
    renderBuilderPage()
    fireEvent.click(await screen.findByRole('tab', { name: 'Nodes' }))
    expect(chatSection()).toHaveAttribute('data-layout', 'rail')
    fireEvent.click(screen.getByRole('button', { name: 'Show the chat' }))
    expect(chatSection()).toHaveAttribute('data-layout', 'narrow')
  })
})

describe('Builder chat width and fold in every tab', () => {
  beforeAll(() => installReactFlowTestEnvironment())
  beforeEach(() => {
    resetSampleAgents()
    resetSampleAgentGraphs()
    window.localStorage.clear()
    vi.spyOn(window, 'innerWidth', 'get').mockReturnValue(1440)
  })
  afterEach(() => vi.restoreAllMocks())

  const handle = () => screen.getByRole('separator', { name: 'Resize the chat' })

  it('folds and opens the chat in Steps too, and the choice is remembered', async () => {
    renderBuilderPage()
    await screen.findByRole('tab', { name: 'Steps' })
    fireEvent.click(screen.getByRole('button', { name: 'Hide the chat' }))
    expect(chatSection()).toHaveAttribute('data-layout', 'rail')
    expect(window.localStorage.getItem(chatRailStorageKey)).toBe('1')
    fireEvent.click(screen.getByRole('button', { name: 'Show the chat' }))
    expect(chatSection()).toHaveAttribute('data-layout', 'wide')
  })

  it('does not fold a narrow window in Steps without a choice', async () => {
    vi.spyOn(window, 'innerWidth', 'get').mockReturnValue(1100)
    renderBuilderPage()
    await screen.findByRole('tab', { name: 'Steps' })
    expect(chatSection()).toHaveAttribute('data-layout', 'wide')
  })

  it('toggles with ⌘\\ (the test host is macOS) even while typing in the chat box', async () => {
    renderBuilderPage()
    await screen.findByRole('tab', { name: 'Steps' })
    fireEvent.keyDown(screen.getByLabelText('Describe a change', { selector: 'textarea' }), { key: '\\', metaKey: true })
    expect(chatSection()).toHaveAttribute('data-layout', 'rail')
    fireEvent.keyDown(window, { key: '\\', metaKey: true })
    expect(chatSection()).toHaveAttribute('data-layout', 'wide')
  })

  it('resizes with the arrow keys, clamps, persists and resets on double click', async () => {
    renderBuilderPage()
    await screen.findByRole('tab', { name: 'Steps' })
    expect(handle()).not.toHaveAttribute('aria-valuenow')
    fireEvent.keyDown(handle(), { key: 'End' })
    expect(chatSection().style.getPropertyValue('--chat-width')).toBe('864px')
    expect(handle()).toHaveAttribute('aria-valuenow', '864')
    expect(handle()).toHaveAttribute('aria-valuemax', '864')
    fireEvent.keyDown(handle(), { key: 'Home' })
    expect(chatSection().style.getPropertyValue('--chat-width')).toBe('320px')
    expect(window.localStorage.getItem(chatPanelWidthStorageKey)).toBe('320')

    fireEvent.doubleClick(handle())
    expect(chatSection().style.getPropertyValue('--chat-width')).toBe('')
    expect(window.localStorage.getItem(chatPanelWidthStorageKey)).toBeNull()
  })

  it('drags the edge with the pointer and stores the last position only at the end', async () => {
    renderBuilderPage()
    await screen.findByRole('tab', { name: 'Steps' })
    const edge = handle()
    edge.setPointerCapture = vi.fn()
    edge.hasPointerCapture = vi.fn(() => true)
    edge.releasePointerCapture = vi.fn()
    vi.spyOn(chatSection(), 'getBoundingClientRect').mockReturnValue({ width: 450 } as DOMRect)
    fireEvent.pointerDown(edge, { button: 0, clientX: 450, pointerId: 1 })
    fireEvent.pointerMove(edge, { clientX: 550, pointerId: 1 })
    expect(chatSection().style.getPropertyValue('--chat-width')).toBe('550px')
    expect(window.localStorage.getItem(chatPanelWidthStorageKey)).toBeNull()
    fireEvent.pointerMove(edge, { clientX: 5000, pointerId: 1 })
    expect(chatSection().style.getPropertyValue('--chat-width')).toBe('864px')
    fireEvent.pointerUp(edge, { clientX: 5000, pointerId: 1 })
    expect(window.localStorage.getItem(chatPanelWidthStorageKey)).toBe('864')
    expect(document.body.style.userSelect).toBe('')
  })

  it('starts with the stored width, clamped to a smaller window', async () => {
    window.localStorage.setItem(chatPanelWidthStorageKey, '800')
    vi.spyOn(window, 'innerWidth', 'get').mockReturnValue(1000)
    renderBuilderPage()
    await screen.findByRole('tab', { name: 'Steps' })
    expect(chatSection().style.getPropertyValue('--chat-width')).toBe('600px')
  })

  it('has no resize edge while the chat is folded', async () => {
    window.localStorage.setItem(chatRailStorageKey, '1')
    renderBuilderPage()
    await screen.findByRole('tab', { name: 'Steps' })
    expect(screen.queryByRole('separator', { name: 'Resize the chat' })).not.toBeInTheDocument()
  })
})

describe('chat rail preference storage', () => {
  afterEach(() => vi.restoreAllMocks())

  it('reads and writes the choice', () => {
    window.localStorage.clear()
    expect(readChatRailPreference()).toBeNull()
    writeChatRailPreference(true)
    expect(readChatRailPreference()).toBe(true)
    writeChatRailPreference(false)
    expect(readChatRailPreference()).toBe(false)
  })

  it('works without storage (blocked site data)', () => {
    vi.spyOn(Storage.prototype, 'getItem').mockImplementation(() => {
      throw new Error('blocked')
    })
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
      throw new Error('blocked')
    })
    expect(readChatRailPreference()).toBeNull()
    expect(() => writeChatRailPreference(true)).not.toThrow()
  })
})
