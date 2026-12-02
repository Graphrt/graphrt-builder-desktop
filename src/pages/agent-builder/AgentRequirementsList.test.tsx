import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { AgentRequirementsList, type BuilderRequirement } from './AgentRequirementsList'

function renderList(requirements: BuilderRequirement[]) {
  const onSaveSecret = vi.fn(async () => undefined)
  const onSaveSetting = vi.fn(async () => undefined)
  render(
    <MemoryRouter>
      <AgentRequirementsList requirements={requirements} onSaveSecret={onSaveSecret} onSaveSetting={onSaveSetting} />
    </MemoryRouter>,
  )
  return { onSaveSecret, onSaveSetting }
}

describe('AgentRequirementsList', () => {
  it('asks for a plain setting in a visible field and saves it with the agent', async () => {
    const { onSaveSecret, onSaveSetting } = renderList([
      { label: 'WEBSITE_URL', isConnected: false, connectPath: '/connections/secrets', secretName: 'WEBSITE_URL', isSetting: true },
    ])

    fireEvent.click(screen.getByRole('button', { name: /WEBSITE_URL/ }))
    const field = screen.getByLabelText(/WEBSITE_URL/)
    expect(field).toHaveAttribute('type', 'text')
    expect(screen.getByText(/saved with the agent/)).toBeInTheDocument()
    fireEvent.change(field, { target: { value: 'https://catalystlabs.id' } })
    fireEvent.click(screen.getByRole('button', { name: 'Save' }))

    await waitFor(() => expect(onSaveSetting).toHaveBeenCalledWith('WEBSITE_URL', 'https://catalystlabs.id'))
    expect(onSaveSecret).not.toHaveBeenCalled()
  })

  it('keeps a secret masked and saves it in the keychain', async () => {
    const { onSaveSecret, onSaveSetting } = renderList([
      { label: 'MAPS_API_KEY', isConnected: false, connectPath: '/connections/secrets', secretName: 'MAPS_API_KEY', isSetting: false },
    ])

    fireEvent.click(screen.getByRole('button', { name: /MAPS_API_KEY/ }))
    const field = screen.getByLabelText(/MAPS_API_KEY/)
    expect(field).toHaveAttribute('type', 'password')
    fireEvent.change(field, { target: { value: 'key-value' } })
    fireEvent.click(screen.getByRole('button', { name: 'Save' }))

    await waitFor(() => expect(onSaveSecret).toHaveBeenCalledWith('MAPS_API_KEY', 'key-value'))
    expect(onSaveSetting).not.toHaveBeenCalled()
  })
})
