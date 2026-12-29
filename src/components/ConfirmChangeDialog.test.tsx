import { render, screen } from '@testing-library/react'
import { ConfirmChangeDialog } from './ConfirmChangeDialog'

describe('ConfirmChangeDialog', () => {
  it('can be scrolled to its top in a window lower than the box: it is not centred inside the scrolling area', () => {
    render(
      <ConfirmChangeDialog title="Try cheaper models?" confirmLabel="I agree" cancelLabel="Cancel" onConfirm={() => {}} onCancel={() => {}}>
        <p>Long text</p>
      </ConfirmChangeDialog>,
    )
    const overlay = screen.getByRole('dialog')
    expect(overlay).toHaveClass('overflow-y-auto')
    // `items-center` would push the top of a tall box above the scroll area; `m-auto` centres it only when it fits.
    expect(overlay).not.toHaveClass('items-center')
    expect(screen.getByRole('heading', { name: 'Try cheaper models?' }).parentElement).toHaveClass('m-auto')
  })
})
