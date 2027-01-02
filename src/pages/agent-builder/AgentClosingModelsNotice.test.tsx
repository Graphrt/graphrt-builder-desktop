import { act, fireEvent, render, screen, within } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { BackendError } from '@/api/client'
import * as lifecycle from '@/api/modelLifecycle'
import type { Agent } from '@/api/types'
import type { AgentClosingModels, ClosingModel, SettingChange } from '@/api/modelLifecycle'
import { readStoredAgent, resetSampleAgentStore } from '@/api/sampleBackend/sampleAgentStore'
import { setHostKindForTests } from '@/host'
import { setLocale } from '@/i18n'
import { AgentClosingModelsNotice, describeSettingChanges, projectSentences } from './AgentClosingModelsNotice'

/** gpt-4o-mini after its day, as a step's own model and as another step's memory model. */
const mixed: ClosingModel = {
  provider: 'openai',
  model: 'gpt-4o-mini',
  closes: '2027-01-14',
  replacement: 'gpt-5.4-mini',
  answeredBy: null,
  closed: true,
  price: { input: 0.15, output: 0.6 },
  replacementPrice: { input: 0.75, output: 4.5 },
  steps: [
    { id: 'write', title: 'Write the answer', place: 'step' },
    { id: 'helper', title: 'helper', place: 'memory' },
  ],
}

const change = (fix: SettingChange['fix'], place: SettingChange['place'] = 'step', model = 'claude-opus-5-5'): SettingChange => ({
  stepId: 'write',
  stepTitle: 'Write the answer',
  place,
  provider: 'anthropic',
  model,
  fix,
})

function answer(extra: Partial<AgentClosingModels> = {}): AgentClosingModels {
  return { models: [mixed], settingChanges: [], projectWorkflows: [], project: null, helpers: [], ...extra }
}

function renderNotice(props: { isOnline?: boolean; onlineVersion?: number | null } = {}) {
  const agent = readStoredAgent('maps-leads')
  render(
    <MemoryRouter>
      <AgentClosingModelsNotice agent={agent} isOnline={props.isOnline ?? false} onlineVersion={props.onlineVersion ?? null} />
    </MemoryRouter>,
  )
  return agent
}

beforeEach(() => resetSampleAgentStore())
afterEach(() => {
  vi.restoreAllMocks()
  setHostKindForTests(null)
})

describe('the note of an agent on a closing model', () => {
  it('says what happens in each place with its own steps, in English and Indonesian', async () => {
    vi.spyOn(lifecycle, 'listClosingModels').mockResolvedValue(answer())
    const { unmount } = render(
      <MemoryRouter>
        <AgentClosingModelsNotice agent={readStoredAgent('maps-leads')} isOnline={false} />
      </MemoryRouter>,
    )
    const line = await screen.findByText(/OpenAI shut down gpt-4o-mini on 14 January 2027\./)
    expect(line).toHaveTextContent('The steps that use it stop with an error (Write the answer).')
    expect(line).toHaveTextContent('New notes are no longer added to the memory graph (memory of helper). The step itself goes on.')
    expect(line).not.toHaveTextContent('(Write the answer, helper)')
    unmount()

    setLocale('id')
    renderNotice()
    const indonesian = await screen.findByText(/OpenAI sudah menutup gpt-4o-mini pada 14 Januari 2027\./)
    expect(indonesian).toHaveTextContent('Langkah yang memakainya berhenti dengan error (Write the answer).')
    expect(indonesian).toHaveTextContent('Catatan baru tidak lagi masuk ke grafik memori (memori di helper). Langkahnya sendiri tetap berjalan.')
  })

  it('names DeepSeek, an unknown price and thinking turned off, in English and Indonesian', async () => {
    const deepseek: ClosingModel = {
      provider: 'deepseek',
      model: 'deepseek-chat',
      closes: '2026-07-24',
      replacement: 'deepseek-flash',
      answeredBy: null,
      closed: true,
      price: null,
      replacementPrice: null,
      steps: [{ id: 'write', title: 'Write the answer', place: 'step' }],
    }
    const changes = [
      { ...change({ fix: 'turnThinkingOff', tools: false }, 'step', 'deepseek-flash'), provider: 'deepseek' },
      { ...change({ fix: 'turnThinkingOff', tools: true }, 'step', 'deepseek-flash'), provider: 'deepseek', stepId: 'ask', stepTitle: 'Ask the helper' },
    ]
    expect(describeSettingChanges(changes)).toEqual([
      'Write the answer: deepseek-flash thinks before it answers by default. The old model did not, so thinking is turned off and the step works as before.',
      'Ask the helper: deepseek-flash uses tools here only without thinking, so thinking is turned off.',
    ])
    const more = [
      { ...change({ fix: 'jsonSchemaAsJsonObject' }, 'step', 'deepseek-flash'), provider: 'deepseek' },
      { ...change({ fix: 'backupThinks' }, 'backup', 'deepseek-flash'), provider: 'deepseek', stepId: 'other', stepTitle: 'Other' },
      { ...change({ fix: 'removeThinkingOff' }, 'backup', 'my-gpt'), provider: 'azure-openai', stepId: 'third', stepTitle: 'Third' },
    ]
    expect(describeSettingChanges(more)).toEqual([
      'Write the answer: deepseek-flash takes no JSON schema for a structured answer. On this computer the app asks it for JSON with the schema in the prompt. An online copy sends the schema, so there this step fails.',
      'Other: the backup deepseek-flash thinks before it answers. The old backup did not, and a backup has no settings of its own, so when it steps in its thinking counts in the step’s output limit.',
      'Third: the backup my-gpt does not take all of this step’s settings. On this computer the app adjusts them when it steps in. An online copy sends them as they are, so there the backup may refuse the call.',
    ])
    setHostKindForTests('web')
    expect(describeSettingChanges([more[0]])).toEqual([
      'Write the answer: deepseek-flash takes no JSON schema for a structured answer. In the editor the app asks it for JSON with the schema in the prompt. The published agent sends the schema, so there this step fails.',
    ])
    setLocale('id')
    expect(describeSettingChanges([more[0]])[0]).toContain('Agent yang dipublikasikan mengirim skemanya')
    setLocale('en')
    setHostKindForTests(null)
    vi.spyOn(lifecycle, 'listClosingModels').mockResolvedValue(answer({ models: [deepseek], settingChanges: changes }))
    const { unmount } = render(
      <MemoryRouter>
        <AgentClosingModelsNotice agent={readStoredAgent('maps-leads')} isOnline={false} />
      </MemoryRouter>,
    )
    expect(await screen.findByText(/DeepSeek shut down deepseek-chat on 24 July 2026\./)).toBeInTheDocument()
    fireEvent.click(await screen.findByRole('button', { name: 'Switch to the suggested models' }))
    const dialog = await screen.findByRole('dialog', { name: 'Switch the models of this agent?' })
    expect(within(dialog).getByText(/The new model can cost more per run/)).toBeInTheDocument()
    expect(within(dialog).getByText('The app does not know the price of deepseek-flash')).toBeInTheDocument()
    unmount()

    setLocale('id')
    expect(describeSettingChanges(changes)[0]).toBe(
      'Di langkah Write the answer, deepseek-flash secara bawaan berpikir dulu sebelum menjawab. Model lama tidak, jadi mode berpikir dimatikan dan langkahnya bekerja seperti sebelumnya.',
    )
    renderNotice()
    expect(await screen.findByText(/DeepSeek sudah menutup deepseek-chat pada 24 Juli 2026\./)).toBeInTheDocument()
    fireEvent.click(await screen.findByRole('button', { name: 'Ganti ke model yang disarankan' }))
    expect(await screen.findByText('Yang ikut berubah di langkahnya')).toBeInTheDocument()
  })

  it('lists each setting change once, the step left on its model and the limit thinking counts in', async () => {
    const changes = [
      change({ fix: 'removeSampling', setting: 'temperature' }),
      change({ fix: 'removeThinkingOff' }),
      change({ fix: 'thinkingCountsInMaxTokens', max_tokens: 300 }),
      { ...change({ fix: 'endsWithAssistant' }), stepId: 'lead', stepTitle: 'Start the answer' },
      // A backup that refuses two settings: one line.
      change({ fix: 'removeSampling', setting: 'temperature' }, 'backup', 'claude-sonnet-5-5'),
      change({ fix: 'noForcedTool' }, 'backup', 'claude-sonnet-5-5'),
      // A level left out because tools need none: said by the none line alone.
      change({ fix: 'setEffort', key: 'reasoning_effort', from: null, to: 'none', tools: true }, 'step', 'gpt-5.4'),
      change({ fix: 'removeEffort', key: 'effort', from: 'high' }, 'step', 'gpt-5.4'),
    ]
    expect(describeSettingChanges(changes)).toEqual([
      'Write the answer: claude-opus-5-5 does not take the temperature setting, so it is left out.',
      'Write the answer: claude-opus-5-5 does not let thinking be turned off, so that setting is left out.',
      'Write the answer: claude-opus-5-5 may think before it answers, and that thinking counts in the step’s limit of 300 tokens. The limit stays as it is. Raise it if answers come back cut off.',
      'Start the answer stays on its model. Its prompt ends with an Assistant message, which claude-opus-5-5 refuses. End the prompt with a User message, then switch again.',
      'Write the answer: the backup claude-sonnet-5-5 does not take all of this step’s settings. On this computer the app adjusts them when it steps in. An online copy sends them as they are, so there the backup may refuse the call.',
      'Write the answer: gpt-5.4 uses tools only without extra reasoning, so reasoning is set to none.',
    ])
    vi.spyOn(lifecycle, 'listClosingModels').mockResolvedValue(answer({ settingChanges: changes }))
    renderNotice()
    fireEvent.click(await screen.findByRole('button', { name: 'Switch to the suggested models' }))
    const dialog = await screen.findByRole('dialog', { name: 'Switch the models of this agent?' })
    const list = within(dialog).getByText('What else changes in the steps').parentElement!
    expect(within(list).getAllByRole('listitem')).toHaveLength(6)
  })

  it('names the project files to change, the project workflow with its date, and each helper agent', async () => {
    const linkedOnly = answer({
      models: [],
      projectWorkflows: [{ workflow: 'store-total', models: [{ ...mixed, steps: [{ id: 'sum', title: 'Add it up', place: 'step' }] }] }],
      project: { writesFolder: false, mainFile: 'workflows/shop.yaml', configModel: 'openai/gpt-4o-mini' },
      helpers: [{ agentId: 'pricing', name: 'Pricing', models: [mixed] }],
    })
    vi.spyOn(lifecycle, 'listClosingModels').mockResolvedValue(linkedOnly)
    renderNotice({ isOnline: true })
    expect(await screen.findByText('A model this agent uses was shut down')).toBeInTheDocument()
    expect(screen.getByText('In the project workflow store-total')).toBeInTheDocument()
    expect(screen.getByText(/OpenAI shut down gpt-4o-mini on 14 January 2027\. The steps that use it stop with an error \(Add it up\)\. The app suggests gpt-5\.4-mini\./)).toBeInTheDocument()
    expect(screen.getByText('Change the model in the files of the workflows above, then press Reload from folder.')).toBeInTheDocument()
    expect(screen.queryByText(/The switch/)).not.toBeInTheDocument()
    expect(screen.getByText('graphrt.yaml in the project folder sets openai/gpt-4o-mini for every AI step. Change that line, it wins over the workflow files.')).toBeInTheDocument()
    expect(screen.getByRole('link', { name: 'Pricing' })).toHaveAttribute('href', '/agents/pricing/steps')
    expect(screen.getByText(/This agent is online and carries its helpers/)).toBeInTheDocument()
  })

  it('says in Studio that the project is a copy to import again, and that a backup may refuse the call', () => {
    setHostKindForTests('web')
    const project = { writesFolder: false, mainFile: 'workflows/shop.yaml', configModel: null }
    expect(projectSentences(answer({ project }))).toEqual(['The app keeps a copy of this project. Change the model in the project’s files and import it again.'])
    expect(describeSettingChanges([change({ fix: 'removeSampling', setting: 'temperature' }, 'backup', 'claude-sonnet-5-5')])).toEqual([
      'Write the answer: the backup claude-sonnet-5-5 does not take all of this step’s settings, so it may refuse the call when it steps in.',
    ])
    setHostKindForTests(null)
    expect(projectSentences(answer({ project: { ...project, writesFolder: true } }))).toEqual(['The switch also writes workflows/shop.yaml in the project folder.'])
    // After the switch, or a folder the app could not write: the main file is still named.
    expect(projectSentences(answer({ models: [], project: { ...project, mainFileClosing: true } }))).toEqual([
      'workflows/shop.yaml in the project folder still uses the old model, and the next change in the folder brings it back. Change the model there, then press Reload from folder.',
    ])
  })

  it('shows a refused switch in the dialog and opens clean the next time', async () => {
    vi.spyOn(lifecycle, 'listClosingModels').mockResolvedValue(answer())
    vi.spyOn(lifecycle, 'replaceClosingModels').mockRejectedValue(new BackendError('builder_busy', 'busy'))
    renderNotice()
    fireEvent.click(await screen.findByRole('button', { name: 'Switch to the suggested models' }))
    fireEvent.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Switch to the suggested models' }))
    expect(await within(screen.getByRole('dialog')).findByRole('alert')).toHaveTextContent('The builder is changing this agent right now.')
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }))
    fireEvent.click(screen.getByRole('button', { name: 'Switch to the suggested models' }))
    expect(within(await screen.findByRole('dialog')).queryByRole('alert')).not.toBeInTheDocument()
  })

  it('keeps the note, its button and the open question while newer versions of the agent are read', async () => {
    const agent = readStoredAgent('maps-leads')
    let answerLatestRead: (closing: AgentClosingModels) => void = () => undefined
    vi.spyOn(lifecycle, 'listClosingModels')
      .mockResolvedValueOnce(answer())
      .mockImplementation(() => new Promise((resolve) => (answerLatestRead = resolve)))
    const noticeOf = (shownAgent: Agent) => (
      <MemoryRouter>
        <AgentClosingModelsNotice agent={shownAgent} isOnline={false} />
      </MemoryRouter>
    )
    const { rerender } = render(noticeOf(agent))
    const switchButton = await screen.findByRole('button', { name: 'Switch to the suggested models' })

    // A change in the chat saves a new version just before the click: the click still counts.
    rerender(noticeOf({ ...agent, currentVersion: agent.currentVersion + 1 }))
    fireEvent.click(switchButton)
    const question = screen.getByRole('dialog')

    // Another version is saved while the question is open: it stays open.
    rerender(noticeOf({ ...agent, currentVersion: agent.currentVersion + 2 }))
    expect(screen.getByRole('dialog')).toBe(question)

    // The answer for the new version counts: it no longer names a closing model.
    await act(async () => answerLatestRead(answer({ models: [] })))
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    expect(screen.queryByText(/OpenAI shut down gpt-4o-mini/)).not.toBeInTheDocument()
  })

  it('never shows the models of another agent while that agent is read', async () => {
    const agent = readStoredAgent('maps-leads')
    vi.spyOn(lifecycle, 'listClosingModels').mockResolvedValueOnce(answer()).mockReturnValue(new Promise(() => undefined))
    const noticeOf = (shownAgent: Agent) => (
      <MemoryRouter>
        <AgentClosingModelsNotice agent={shownAgent} isOnline={false} />
      </MemoryRouter>
    )
    const { rerender } = render(noticeOf(agent))
    await screen.findByText(/OpenAI shut down gpt-4o-mini/)
    rerender(noticeOf({ ...agent, id: 'another-agent' }))
    expect(screen.queryByText(/OpenAI shut down gpt-4o-mini/)).not.toBeInTheDocument()
  })

  it('stays while the version online still uses a listed model, after the current one was switched', async () => {
    const agent = readStoredAgent('maps-leads')
    vi.spyOn(lifecycle, 'listClosingModels').mockImplementation(async (_id, version) => (version === null ? answer({ models: [] }) : answer()))
    renderNotice({ isOnline: true, onlineVersion: agent.currentVersion - 1 })
    expect(await screen.findByText(`The online copy still runs version ${agent.currentVersion - 1}, which uses gpt-4o-mini.`)).toBeInTheDocument()
    expect(screen.getByText('A model this agent uses was shut down')).toBeInTheDocument()
  })

  it('says why a step stays on its model, offers no switch that moves nothing, and names a fine-tuned model', async () => {
    const kept = { ...change({ fix: 'endsWithAssistant' }), stepId: 'lead', stepTitle: 'Start the answer' }
    vi.spyOn(lifecycle, 'listClosingModels').mockResolvedValue(answer({ settingChanges: [kept], canSwitch: false }))
    const { unmount } = render(
      <MemoryRouter>
        <AgentClosingModelsNotice agent={readStoredAgent('maps-leads')} isOnline={false} />
      </MemoryRouter>,
    )
    expect(await screen.findByText(/Start the answer stays on its model\. Its prompt ends with an Assistant message/)).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Switch to the suggested models' })).not.toBeInTheDocument()
    unmount()
    vi.spyOn(lifecycle, 'listClosingModels').mockResolvedValue(answer({ models: [{ ...mixed, model: 'ft:gpt-4o-mini-2024-07-18:acme::abc' }] }))
    renderNotice()
    fireEvent.click(await screen.findByRole('button', { name: 'Switch to the suggested models' }))
    expect(await screen.findByRole('dialog')).toHaveTextContent('ft:gpt-4o-mini-2024-07-18:acme::abc is a model trained on your own data. gpt-5.4-mini does not have that training.')
  })

  it('names a step that stops only once, and says shut down only when a model really was', async () => {
    const both = { ...mixed, steps: [{ id: 'write', title: 'Answer', place: 'step' as const }, { id: 'write', title: 'Answer', place: 'memory' as const }] }
    const redirected = { ...mixed, provider: 'gemini', model: 'gemini-2.5-flash', answeredBy: 'gemini-3.5-flash-lite', replacement: 'gemini-3.5-flash-lite' }
    vi.spyOn(lifecycle, 'listClosingModels').mockResolvedValue(answer({ models: [{ ...both, closed: false }, redirected] }))
    renderNotice()
    expect(await screen.findByText('A model this agent uses is being shut down')).toBeInTheDocument()
    expect(screen.getByText(/From that day the steps that use it stop with an error \(Answer\)\. The app suggests/)).toBeInTheDocument()
    expect(screen.queryByText(/memory of Answer/)).not.toBeInTheDocument()
  })

  it('always says Switched after the switch, also for an online agent', async () => {
    vi.spyOn(lifecycle, 'listClosingModels').mockResolvedValueOnce(answer()).mockResolvedValue(answer({ models: [] , helpers: [{ agentId: 'pricing', name: 'Pricing', models: [mixed] }] }))
    vi.spyOn(lifecycle, 'replaceClosingModels').mockResolvedValue(readStoredAgent('maps-leads'))
    renderNotice({ isOnline: true })
    fireEvent.click(await screen.findByRole('button', { name: 'Switch to the suggested models' }))
    fireEvent.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Switch to the suggested models' }))
    expect(await screen.findByText(/Switched\. The old version is in the version history\./)).toBeInTheDocument()
  })
})
