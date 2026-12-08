import { screen, within } from '@testing-library/react'
import type { UserEvent } from '@testing-library/user-event'

/**
 * Opens a `Select` and picks an option, like `user.selectOptions` did for the browser's own select.
 *
 * @param user - The user-event instance (UserEvent)
 * @param combobox - The select's trigger (the element with role "combobox") (HTMLElement)
 * @param valueOrLabel - The option's value or its visible label (string)
 */
export async function pickOption(user: UserEvent, combobox: HTMLElement, valueOrLabel: string): Promise<void> {
  if (combobox.getAttribute('aria-expanded') !== 'true') await user.click(combobox)
  const listbox = await screen.findByRole('listbox')
  const options = within(listbox).getAllByRole('option')
  const option = options.find((candidate) => candidate.getAttribute('data-value') === valueOrLabel) ?? options.find((candidate) => candidate.querySelector('[data-select-label]')?.textContent === valueOrLabel) ?? options.find((candidate) => candidate.textContent?.trim() === valueOrLabel)
  if (!option) throw new Error(`No option "${valueOrLabel}" in: ${options.map((candidate) => candidate.textContent).join(' | ')}`)
  await user.click(option)
}

/** The value a `Select` currently shows (what `toHaveValue` read on the browser's own select). */
export function selectValue(combobox: HTMLElement): string {
  return combobox.getAttribute('data-value') ?? ''
}

/** The labels of the options a `Select` offers, opening it if needed; closes it again with Escape. */
export async function optionLabels(user: UserEvent, combobox: HTMLElement): Promise<string[]> {
  await user.click(combobox)
  const listbox = await screen.findByRole('listbox')
  const labels = within(listbox)
    .getAllByRole('option')
    .map((option) => option.querySelector('[data-select-label]')?.textContent ?? option.textContent ?? '')
  await user.keyboard('{Escape}')
  return labels
}

/** Like {@link pickOption} with its own user-event instance, for tests that did not need one. */
export async function chooseOption(combobox: HTMLElement, valueOrLabel: string): Promise<void> {
  const { default: userEvent } = await import('@testing-library/user-event')
  await pickOption(userEvent.setup(), combobox, valueOrLabel)
}

/** The groups of an open or closed `Select` with their option labels, closing it again with Escape (an ungrouped list has one group with an empty title). */
export async function optionGroups(user: UserEvent, combobox: HTMLElement): Promise<Array<{ label: string; options: string[] }>> {
  if (combobox.getAttribute('aria-expanded') !== 'true') await user.click(combobox)
  const listbox = await screen.findByRole('listbox')
  const groups = within(listbox)
    .queryAllByRole('group')
    .map((group) => ({ label: group.getAttribute('aria-label') ?? '', options: within(group).getAllByRole('option').map((option) => option.querySelector('[data-select-label]')?.textContent ?? '') }))
  await user.keyboard('{Escape}')
  return groups
}

/** The values of the options a `Select` offers, opening it if needed and closing it again with Escape. */
export async function optionValues(combobox: HTMLElement): Promise<string[]> {
  const { default: userEvent } = await import('@testing-library/user-event')
  const user = userEvent.setup()
  if (combobox.getAttribute('aria-expanded') !== 'true') await user.click(combobox)
  const values = within(await screen.findByRole('listbox'))
    .getAllByRole('option')
    .map((option) => option.getAttribute('data-value') ?? '')
  await user.keyboard('{Escape}')
  return values
}
