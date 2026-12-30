import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { getDefaultModel } from '@/api/credentials'
import { listClosingModels } from '@/api/modelLifecycle'
import { readStoredAgent, resetSampleAgentStore } from '@/api/sampleBackend/sampleAgentStore'
import { resetSampleCredentials } from '@/api/sampleBackend/credentials'
import { setLocale } from '@/i18n'
import { explainClosedModel, explainErrorKind } from '@/lib/errorHelp'
import { humanizeRunError } from '@/pages/agent-run/runErrorText'
import { AgentClosingModelsNotice } from '@/pages/agent-builder/AgentClosingModelsNotice'
import { DefaultModelClosingNotice } from './ClosingModelNotices'

/** The preview's day (`src/api/sampleBackend/modelLifecycle.ts`): never the real date. */
function pretendItIs(day: string) {
  localStorage.setItem('graphrt.sample.today', day)
}

const closed = { provider: 'openai', model: 'gpt-4o-mini', closes: '2027-01-14', replacement: 'gpt-5.4-mini' }

beforeEach(() => {
  resetSampleCredentials()
  resetSampleAgentStore()
})
afterEach(() => localStorage.removeItem('graphrt.sample.today'))

describe('the saved default model on the list', () => {
  it('says in Connections when it closes, shows both prices and switches in one click', async () => {
    pretendItIs('2027-01-13')
    const onSwitched = vi.fn()
    render(<DefaultModelClosingNotice place="connections" onSwitched={onSwitched} />)
    expect(await screen.findByText('OpenAI shuts down gpt-4o-mini on 14 January 2027')).toBeInTheDocument()
    expect(screen.getByText(/gpt-4o-mini is your default model\. New agents and the builder use it/)).toBeInTheDocument()
    expect(screen.getByText('gpt-4o-mini costs $0.15 for what it reads and $0.60 for what it writes')).toBeInTheDocument()
    expect(screen.getByText('gpt-5.4-mini costs $0.75 for what it reads and $4.50 for what it writes')).toBeInTheDocument()

    fireEvent.click(screen.getByRole('button', { name: 'Switch to gpt-5.4-mini' }))
    await waitFor(() => expect(onSwitched).toHaveBeenCalled())
    expect(await getDefaultModel()).toEqual({ provider: 'openai', name: 'gpt-5.4-mini' })
    await waitFor(() => expect(screen.queryByRole('status')).not.toBeInTheDocument())
  })

  it('says after the day that the builder goes on with the suggested model, in English and Indonesian', async () => {
    pretendItIs('2027-01-20')
    const { unmount } = render(<DefaultModelClosingNotice place="builder" />)
    expect(await screen.findByText('OpenAI shut down gpt-4o-mini on 14 January 2027')).toBeInTheDocument()
    expect(screen.getByText('This build uses gpt-5.4-mini because gpt-4o-mini, your default model, was shut down.')).toBeInTheDocument()
    unmount()

    setLocale('id')
    const builder = render(<DefaultModelClosingNotice place="builder" />)
    expect(await screen.findByText('Builder memakai gpt-5.4-mini karena gpt-4o-mini, model bawaan kamu, sudah ditutup.')).toBeInTheDocument()
    builder.unmount()
    render(<DefaultModelClosingNotice place="connections" />)
    expect(await screen.findByText('OpenAI sudah menutup gpt-4o-mini pada 14 Januari 2027')).toBeInTheDocument()
    expect(screen.getByText('gpt-4o-mini masih tersimpan sebagai model bawaan kamu. Sampai kamu memilih model lain, builder memakai gpt-5.4-mini sebagai gantinya.')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Ganti ke gpt-5.4-mini' })).toBeInTheDocument()
  })
})

describe('an agent on a closing model', () => {
  function renderNotice(isOnline = false, onSwitched = vi.fn()) {
    const agent = readStoredAgent('maps-leads')
    render(
      <MemoryRouter>
        <AgentClosingModelsNotice agent={agent} isOnline={isOnline} onSwitched={onSwitched} />
      </MemoryRouter>,
    )
    return { agent, onSwitched }
  }

  it('names the model, the date, the suggestion and both prices, and changes nothing without a click', async () => {
    pretendItIs('2027-01-13')
    const { agent } = renderNotice()
    expect(await screen.findByText('A model this agent uses is being shut down')).toBeInTheDocument()
    expect(screen.getByText(/OpenAI shuts down gpt-4o-mini on 14 January 2027\. From that day the steps that use it stop with an error \(Write a short message\)\. The app suggests gpt-5\.4-mini\./)).toBeInTheDocument()
    expect(screen.getByText('gpt-5.4-mini costs $0.75 for what it reads and $4.50 for what it writes')).toBeInTheDocument()
    expect(readStoredAgent('maps-leads').currentVersion).toBe(agent.currentVersion)
    expect((await listClosingModels('maps-leads')).models).toHaveLength(1)
  })

  it('switches every listed model as a new version after the person confirms, and says to update the online copy', async () => {
    pretendItIs('2027-01-20')
    const { agent, onSwitched } = renderNotice(true)
    expect(await screen.findByText('A model this agent uses was shut down')).toBeInTheDocument()
    expect(screen.getByText(/shut down gpt-4o-mini on 14 January 2027\. The steps that use it stop with an error/)).toBeInTheDocument()
    expect(screen.getByText('This agent is also online. The online copy keeps the old model until you update it there too.')).toBeInTheDocument()

    fireEvent.click(screen.getByRole('button', { name: 'Switch to the suggested models' }))
    const dialog = await screen.findByRole('dialog', { name: 'Switch the models of this agent?' })
    expect(dialog).toHaveTextContent('The old version stays in the version history and you can restore it.')
    fireEvent.click(screen.getAllByRole('button', { name: 'Switch to the suggested models' }).at(-1)!)

    expect(await screen.findByText('Switched. The old version is in the version history.')).toBeInTheDocument()
    expect(onSwitched).toHaveBeenCalled()
    // The online copy runs the release in use: the new version is released first.
    expect(screen.getByText('The online copy runs the release in use. Check and release the new version first, then update the online copy.')).toBeInTheDocument()
    expect(screen.getByRole('link', { name: 'Test & release' })).toBeInTheDocument()
    expect(screen.queryByRole('link', { name: 'Update with latest changes' })).not.toBeInTheDocument()
    const changed = readStoredAgent('maps-leads')
    expect(changed.currentVersion).toBe(agent.currentVersion + 1)
    expect(changed.flowYaml).toContain('name: gpt-5.4-mini')
    expect((await listClosingModels('maps-leads')).models).toEqual([])
  })

  it('reads the same facts in Indonesian', async () => {
    pretendItIs('2027-01-20')
    setLocale('id')
    renderNotice()
    expect(await screen.findByText('Model yang dipakai agent ini sudah ditutup')).toBeInTheDocument()
    expect(screen.getByText(/OpenAI sudah menutup gpt-4o-mini pada 14 Januari 2027\. Langkah yang memakainya berhenti dengan error \(Write a short message\)\. Aplikasi menyarankan gpt-5\.4-mini\./)).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Ganti ke model yang disarankan' })).toBeInTheDocument()
  })
})

describe('the error of a step on a closed model', () => {
  it('says which model, since when and what to switch to, instead of try again', () => {
    expect(explainErrorKind('model_closed')?.family).toBe('modelClosed')
    const help = explainClosedModel(closed)
    expect(help.headline).toBe('OpenAI shut down gpt-4o-mini on 14 January 2027')
    expect(help.nextStep).toBe('Open the agent and switch its steps to gpt-5.4-mini with one click, then run it again.')
    const humanized = humanizeRunError('OpenAI shut down the model gpt-4o-mini on 14 January 2027 …', null, 'model_closed', closed)
    expect(humanized.summary).toBe('OpenAI shut down gpt-4o-mini on 14 January 2027')
    expect(humanized.summary).not.toMatch(/try again/i)
  })

  it('says the same in Indonesian', () => {
    setLocale('id')
    const help = explainClosedModel(closed)
    expect(help.headline).toBe('OpenAI sudah menutup gpt-4o-mini pada 14 Januari 2027')
    expect(help.nextStep).toBe('Buka agent ini, ganti langkahnya ke gpt-5.4-mini dengan satu klik, lalu jalankan lagi.')
    expect(humanizeRunError('raw', null, 'model_closed', closed).summary).toBe(help.headline)
  })

  it('keeps the general words for a refused request that is not a closed model', () => {
    expect(humanizeRunError('The model `x` does not exist', null, 'model_bad_request').summary).toBe('The AI model could not handle this request')
  })
})
