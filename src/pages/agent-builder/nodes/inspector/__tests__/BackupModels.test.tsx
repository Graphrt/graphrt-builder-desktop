import { act, fireEvent, screen, within } from '@testing-library/react'
import { setApiKey } from '@/api/credentials'
import { resetSampleAgentGraphs } from '@/api/sampleBackend/agentGraph'
import { resetSampleAgents } from '@/api/sampleBackend/agents'
import { resetSampleCredentials } from '@/api/sampleBackend/credentials'
import { addFixtureNodes, currentNode, harness, renderInspector } from './inspectorTestHarness'

/** “Backup models” under a model step's model: `model.fallbacks`, in order. */
describe('Backup models', () => {
  beforeEach(async () => {
    resetSampleAgents()
    resetSampleAgentGraphs()
    resetSampleCredentials()
    await addFixtureNodes()
  })

  it('adds backups from other services, reorders and removes them, each an undoable edit', async () => {
    await setApiKey('anthropic', 'sk-ant-sample')
    await setApiKey('gemini', 'gm-sample')
    await renderInspector('write_message')
    const add = await screen.findByRole('combobox', { name: 'Backup models' })
    // The main model's own service is not offered: it would go down with it.
    const offered = within(add).getAllByRole('option').map((option) => option.textContent)
    expect(offered.some((text) => text?.startsWith('openai'))).toBe(false)
    const anthropic = within(add).getAllByRole('option').find((option) => option.textContent?.startsWith('anthropic'))!
    fireEvent.change(add, { target: { value: (anthropic as HTMLOptionElement).value } })
    const gemini = within(screen.getByRole('combobox', { name: 'Backup models' }))
      .getAllByRole('option')
      .find((option) => option.textContent?.startsWith('gemini'))!
    fireEvent.change(screen.getByRole('combobox', { name: 'Backup models' }), { target: { value: (gemini as HTMLOptionElement).value } })

    const providers = () => (currentNode('write_message').config.model as { fallbacks?: Array<{ provider: string }> }).fallbacks?.map((entry) => entry.provider)
    expect(providers()).toEqual(['anthropic', 'gemini'])
    const list = screen.getByRole('list', { name: 'Backup models' })
    expect(within(list).getAllByRole('listitem')).toHaveLength(2)

    fireEvent.click(screen.getByRole('button', { name: /^Move Google Gemini .* up$/ }))
    expect(providers()).toEqual(['gemini', 'anthropic'])
    expect(harness.controller?.pendingDescriptions.at(-1)).toContain('changed the order of the backup models')

    fireEvent.click(screen.getByRole('button', { name: /^Remove Google Gemini/ }))
    fireEvent.click(screen.getByRole('button', { name: /^Remove Anthropic/ }))
    expect(currentNode('write_message').config.model).toEqual({ provider: 'openai', name: 'gpt-4o-mini' })

    act(() => harness.controller?.undo())
    expect(providers()).toEqual(['anthropic'])
  })
})
