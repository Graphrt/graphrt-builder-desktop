import { describe, expect, it, vi } from 'vitest'
import { withCreditDialog } from './builder'
import { onCreditRefusal } from './client'

describe('a build that waits for Graphrt Credit', () => {
  it('opens the credit dialog with the router words and still passes the progress on', () => {
    const dialog = vi.fn()
    const unsubscribe = onCreditRefusal(dialog)
    const progress = vi.fn()
    const listener = withCreditDialog(progress)

    listener({ stage: 'drafting', message: 'Waiting for your confirmation', credit: { reason: 'confirm_required', detail: 'a large part of your balance', confirmToken: 'cft1.mock.sig' } })
    listener({ stage: 'drafting', message: 'Drafting the steps' })
    unsubscribe()

    expect(dialog).toHaveBeenCalledTimes(1)
    expect(dialog).toHaveBeenCalledWith({ reason: 'confirm_required', detail: 'a large part of your balance', confirmToken: 'cft1.mock.sig' })
    expect(progress).toHaveBeenCalledTimes(2)
  })
})
