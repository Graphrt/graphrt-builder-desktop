import { render, screen } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { ConnectorKindGrid, signsInOnline } from './ConnectorWizard'

const airgapped = vi.hoisted(() => ({ value: false }))
vi.mock('@/hooks/useAirgapped', () => ({ useAirgapped: () => airgapped.value }))

describe('ConnectorKindGrid without the internet', () => {
  beforeEach(() => {
    airgapped.value = false
  })

  it('offers every source type online', () => {
    render(<ConnectorKindGrid onSelect={() => undefined} />)
    expect(screen.getAllByRole('button')).toHaveLength(5)
    expect(screen.queryByRole('note')).toBeNull()
  })

  it('leaves out the sources that sign in to a public service and says why', () => {
    airgapped.value = true
    render(<ConnectorKindGrid onSelect={() => undefined} />)
    expect(screen.getAllByRole('button')).toHaveLength(2)
    expect(screen.getByRole('note').textContent).toContain('no internet')
  })

  it('names the public sign in sources', () => {
    expect(['website', 'api', 'google_drive', 'notion', 'sharepoint'].filter((kind) => signsInOnline(kind as never))).toEqual(['google_drive', 'notion', 'sharepoint'])
  })
})
