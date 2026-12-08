import { render, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { useState } from 'react'
import { describe, expect, it, vi } from 'vitest'
import { ModelProviderLogo } from './ModelProviderLogo'
import { Select, type SelectGroup, type SelectOption } from './Select'

const fruit: SelectOption[] = [
  { value: 'apple', label: 'Apple', description: 'Crunchy' },
  { value: 'banana', label: 'Banana' },
  { value: 'cherry', label: 'Cherry', disabled: true },
  { value: 'date', label: 'Date' },
]

function Harness({ options = fruit, groups, onChange, ...rest }: { options?: SelectOption[]; groups?: SelectGroup[]; onChange?: (value: string) => void; disabled?: boolean; searchable?: boolean; initial?: string }) {
  const [value, setValue] = useState(rest.initial ?? 'apple')
  return (
    <>
      <Select ariaLabel="Fruit" value={value} options={groups ? undefined : options} groups={groups} disabled={rest.disabled} searchable={rest.searchable} onChange={(next) => (setValue(next), onChange?.(next))} />
      <button type="button">after</button>
    </>
  )
}

describe('Select', () => {
  it('shows the chosen label and its logo on the trigger', () => {
    render(<Select ariaLabel="Model" value="openai" onChange={() => {}} options={[{ value: 'openai', label: 'OpenAI', icon: <ModelProviderLogo provider="openai" /> }]} />)
    const trigger = screen.getByRole('combobox', { name: 'Model' })
    expect(trigger).toHaveTextContent('OpenAI')
    expect(trigger.querySelector('[data-provider-logo="openai"]')).not.toBeNull()
  })

  it('opens on click, picks an option with the mouse and returns focus to the trigger', async () => {
    const user = userEvent.setup()
    const onChange = vi.fn()
    render(<Harness onChange={onChange} />)
    const trigger = screen.getByRole('combobox', { name: 'Fruit' })
    expect(trigger).toHaveAttribute('aria-expanded', 'false')
    await user.click(trigger)
    expect(trigger).toHaveAttribute('aria-expanded', 'true')
    const listbox = screen.getByRole('listbox', { name: 'Fruit' })
    expect(within(listbox).getByRole('option', { name: /Apple/ })).toHaveAttribute('aria-selected', 'true')
    await user.click(within(listbox).getByRole('option', { name: 'Banana' }))
    expect(onChange).toHaveBeenCalledWith('banana')
    expect(screen.queryByRole('listbox')).toBeNull()
    expect(trigger).toHaveTextContent('Banana')
    expect(trigger).toHaveFocus()
  })

  it('shows the one-line description under the label', async () => {
    const user = userEvent.setup()
    render(<Harness />)
    await user.click(screen.getByRole('combobox'))
    expect(within(screen.getByRole('option', { name: /Apple/ })).getByText('Crunchy')).toBeInTheDocument()
  })

  it('works from the keyboard: arrows skip disabled options, Enter picks, Escape closes', async () => {
    const user = userEvent.setup()
    const onChange = vi.fn()
    render(<Harness onChange={onChange} />)
    const trigger = screen.getByRole('combobox')
    trigger.focus()
    await user.keyboard('{ArrowDown}')
    expect(screen.getByRole('listbox')).toBeInTheDocument()
    await user.keyboard('{ArrowDown}{ArrowDown}')
    expect(trigger.getAttribute('aria-activedescendant')).toBe(screen.getByRole('option', { name: 'Date' }).id)
    await user.keyboard('{Enter}')
    expect(onChange).toHaveBeenCalledWith('date')
    expect(trigger).toHaveFocus()
    await user.keyboard('{ArrowUp}')
    expect(screen.getByRole('listbox')).toBeInTheDocument()
    await user.keyboard('{Escape}')
    expect(screen.queryByRole('listbox')).toBeNull()
    expect(trigger).toHaveFocus()
    expect(onChange).toHaveBeenCalledTimes(1)
  })

  it('jumps to an option by typing its first letters', async () => {
    const user = userEvent.setup()
    const onChange = vi.fn()
    render(<Harness onChange={onChange} />)
    screen.getByRole('combobox').focus()
    await user.keyboard('d')
    expect(onChange).toHaveBeenCalledWith('date')
  })

  it('jumps to an option by typing while the list is open', async () => {
    const user = userEvent.setup()
    render(<Harness />)
    screen.getByRole('combobox').focus()
    await user.keyboard('{Enter}b')
    expect(screen.getByRole('combobox').getAttribute('aria-activedescendant')).toBe(screen.getByRole('option', { name: 'Banana' }).id)
  })

  it('does not open or change when disabled, and a disabled option cannot be picked', async () => {
    const user = userEvent.setup()
    const onChange = vi.fn()
    const { unmount } = render(<Harness disabled />)
    expect(screen.getByRole('combobox')).toBeDisabled()
    await user.click(screen.getByRole('combobox'))
    expect(screen.queryByRole('listbox')).toBeNull()
    unmount()
    render(<Harness onChange={onChange} />)
    await user.click(screen.getByRole('combobox'))
    await user.click(screen.getByRole('option', { name: 'Cherry' }))
    expect(onChange).not.toHaveBeenCalled()
    expect(screen.getByRole('option', { name: 'Cherry' })).toHaveAttribute('aria-disabled', 'true')
  })

  it('closes on a click outside and on Tab', async () => {
    const user = userEvent.setup()
    render(<Harness />)
    await user.click(screen.getByRole('combobox'))
    await user.click(screen.getByRole('button', { name: 'after' }))
    expect(screen.queryByRole('listbox')).toBeNull()
    await user.click(screen.getByRole('combobox'))
    await user.tab()
    expect(screen.queryByRole('listbox')).toBeNull()
  })

  it('searches when asked or when there are many options, and says when nothing matches', async () => {
    const user = userEvent.setup()
    const many = Array.from({ length: 12 }, (_, index) => ({ value: `m${index}`, label: `Model ${index}`, keywords: index === 7 ? 'special' : undefined }))
    render(<Harness options={many} initial="m0" />)
    await user.click(screen.getByRole('combobox'))
    const search = screen.getByRole('searchbox')
    expect(search).toHaveFocus()
    await user.type(search, 'model 1')
    expect(screen.getAllByRole('option').map((option) => option.textContent)).toEqual(['Model 1', 'Model 10', 'Model 11'])
    await user.clear(search)
    await user.type(search, 'special')
    expect(screen.getAllByRole('option')).toHaveLength(1)
    await user.keyboard('{Enter}')
    expect(screen.getByRole('combobox')).toHaveTextContent('Model 7')
    await user.click(screen.getByRole('combobox'))
    await user.type(screen.getByRole('searchbox'), 'zzz')
    expect(screen.queryAllByRole('option')).toHaveLength(0)
    expect(screen.getByText('No matches')).toBeInTheDocument()
  })

  it('has no search box for a short list unless asked', async () => {
    const user = userEvent.setup()
    const { unmount } = render(<Harness />)
    await user.click(screen.getByRole('combobox'))
    expect(screen.queryByRole('searchbox')).toBeNull()
    unmount()
    render(<Harness searchable />)
    await user.click(screen.getByRole('combobox'))
    expect(screen.getByRole('searchbox')).toBeInTheDocument()
  })

  it('shows groups with their titles', async () => {
    const user = userEvent.setup()
    render(<Harness groups={[{ label: 'Fruit', options: fruit.slice(0, 2) }, { label: 'Other', options: [{ value: 'nut', label: 'Nut' }] }]} />)
    await user.click(screen.getByRole('combobox'))
    expect(screen.getByRole('group', { name: 'Fruit' })).toBeInTheDocument()
    expect(within(screen.getByRole('group', { name: 'Other' })).getByRole('option', { name: 'Nut' })).toBeInTheDocument()
  })

  it('keeps the list inside an open modal dialog', async () => {
    const user = userEvent.setup()
    render(
      <div role="dialog" aria-modal="true" aria-label="Settings">
        <Harness />
      </div>,
    )
    await user.click(screen.getByRole('combobox'))
    expect(within(screen.getByRole('dialog')).getByRole('listbox')).toBeInTheDocument()
  })

  it('shows the placeholder when the value matches no option', () => {
    render(<Select ariaLabel="Fruit" value="" placeholder="Pick one" onChange={() => {}} options={fruit} />)
    expect(screen.getByRole('combobox')).toHaveTextContent('Pick one')
  })
})

describe('ModelProviderLogo', () => {
  it('draws the Graphrt mark for Graphrt Credit and a neutral cloud for Bedrock', () => {
    const { container } = render(
      <>
        <ModelProviderLogo provider="graphrt" />
        <ModelProviderLogo provider="bedrock" />
      </>,
    )
    expect(container.querySelector('circle[fill="#2DD4BF"]')).not.toBeNull()
    expect(container.querySelector('[data-provider-logo="bedrock"] path')).not.toBeNull()
  })
})
