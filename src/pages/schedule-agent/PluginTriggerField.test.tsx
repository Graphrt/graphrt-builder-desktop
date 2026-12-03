import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import type { AvailablePluginTrigger } from '@/api/pluginTriggerTypes'
import type { FlowInput } from '@/api/types'
import { inputsTheEventLeavesEmpty, PluginTriggerField, type PluginTriggerChoice } from './PluginTriggerField'
import { optionLabels, pickOption } from '@/test/selectUtils'

const recorded: AvailablePluginTrigger = {
  plugin: 'meeting-notes',
  trigger: 'meeting_recorded',
  pluginDisplayName: 'Meeting Notes',
  title: 'When a meeting is recorded',
  description: '',
  eventFields: ['meeting_id'],
  problem: null,
}

function choice(overrides: Partial<PluginTriggerChoice> = {}): PluginTriggerChoice {
  return { available: [recorded], selectedKey: '', setSelectedKey: vi.fn(), save: vi.fn(), ...overrides }
}

describe('PluginTriggerField', () => {
  it('lists the installed plugins’ triggers and picks one', async () => {
    const setSelectedKey = vi.fn()
    render(<PluginTriggerField choice={choice({ setSelectedKey })} />)
    const select = screen.getByLabelText('Also run on an event')
    expect(await optionLabels(userEvent.setup(), select)).toContain('Meeting Notes: When a meeting is recorded')
    await pickOption(userEvent.setup(), select, 'meeting-notes.meeting_recorded')
    expect(setSelectedKey).toHaveBeenCalledWith('meeting-notes.meeting_recorded')
  })

  it('explains a chosen trigger, or why it cannot run', () => {
    const { rerender } = render(<PluginTriggerField choice={choice({ selectedKey: 'meeting-notes.meeting_recorded' })} />)
    expect(screen.getByText('Each event starts one run, with the event as its input')).toBeInTheDocument()
    rerender(
      <PluginTriggerField
        choice={choice({ selectedKey: 'meeting-notes.meeting_recorded', available: [{ ...recorded, problem: 'trust meeting-notes to let it start agents' }] })}
      />,
    )
    expect(screen.getByText('trust meeting-notes to let it start agents')).toBeInTheDocument()
  })

  it('is hidden when no plugin has a trigger', () => {
    const { container } = render(<PluginTriggerField choice={choice({ available: [] })} />)
    expect(container).toBeEmptyDOMElement()
  })

  it('lists the event fields of the chosen trigger', () => {
    render(<PluginTriggerField choice={choice({ selectedKey: 'meeting-notes.meeting_recorded' })} />)
    expect(screen.getByText('The event fills in: meeting_id')).toBeInTheDocument()
  })

  it('warns about required inputs the event does not fill, and only those', () => {
    const inputs: FlowInput[] = [
      { name: 'meeting_id', label: 'Meeting', required: true },
      { name: 'git_repo', label: 'Repository', required: true },
      { name: 'tone', label: 'Tone', required: false },
      { name: 'language', label: 'Language', required: true, defaultValue: 'id' },
    ]
    render(<PluginTriggerField choice={choice({ selectedKey: 'meeting-notes.meeting_recorded' })} inputs={inputs} />)
    expect(screen.getByText(/stops with a missing input: git_repo\./)).toBeInTheDocument()
  })

  it('does not warn when every required input is an event field', () => {
    const inputs: FlowInput[] = [{ name: 'meeting_id', label: 'Meeting', required: true }]
    render(<PluginTriggerField choice={choice({ selectedKey: 'meeting-notes.meeting_recorded' })} inputs={inputs} />)
    expect(screen.queryByText(/missing input/)).not.toBeInTheDocument()
  })
})

describe('inputsTheEventLeavesEmpty', () => {
  it('names the required inputs without an event field of that name', () => {
    const inputs: FlowInput[] = [
      { name: 'repo', label: 'Repository', required: true },
      { name: 'release_tag', label: 'Tag', required: true },
    ]
    expect(inputsTheEventLeavesEmpty(['repo', 'tag', 'name', 'notes'], inputs)).toEqual(['release_tag'])
  })
})
