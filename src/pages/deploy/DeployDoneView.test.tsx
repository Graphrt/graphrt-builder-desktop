import { render, screen } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { noOnlineFeatures, type DeployOutcome } from '@/api/deployTypes'
import { DeployDoneView } from './DeployProgress'

function outcome(memoryKept: boolean | null, memoryUnconfirmed = false, telegramWebhookError: string | null = null): DeployOutcome {
  return {
    view: {
      deployment: {
        agentId: 'shop',
        provider: 'fly',
        deploymentName: 'shop-abc123',
        app: 'shop-abc123',
        url: 'https://shop-abc123.fly.dev',
        region: 'sin',
        mode: 'scale_to_zero',
        deployedVersionLabel: 'v1',
        deployedAgentVersion: 3,
        status: 'working',
        statusMessage: null,
        statusCheckedAt: null,
        createdAt: '2026-11-28T00:00:00Z',
        updatedAt: '2026-11-28T00:00:00Z',
      },
      providerName: 'Fly.io',
      area: null,
      hasChanges: false,
      agentVersion: 3,
      hasApiKey: true,
      features: noOnlineFeatures,
      place: null,
      runtime: { kind: 'current', version: '0.7.0' },
    },
    apiKey: null,
    workflow: 'agent',
    memoryKept,
    memoryUnconfirmed,
    telegramWebhookError,
  }
}

function renderDone(memoryKept: boolean | null, memoryUnconfirmed = false, telegramWebhookError: string | null = null) {
  render(
    <MemoryRouter>
      <DeployDoneView agentId="shop" agentName="Shop assistant" outcome={outcome(memoryKept, memoryUnconfirmed, telegramWebhookError)} />
    </MemoryRouter>,
  )
}

describe('DeployDoneView memory', () => {
  it('says the online copy remembers customers when it keeps memory', () => {
    renderDone(true)
    expect(screen.getByText(/It remembers customers online too/)).toBeInTheDocument()
  })

  it('warns when the online copy does not keep what it remembers', () => {
    renderDone(false)
    expect(screen.getByRole('note')).toHaveTextContent('does not keep what it remembers')
  })

  it('says when the online copy did not confirm that it keeps what it remembers', () => {
    renderDone(null, true)
    expect(screen.getByRole('note')).toHaveTextContent('did not say whether it keeps what it remembers')
  })

  it('says nothing about memory for an agent that does not remember', () => {
    renderDone(null)
    expect(screen.queryByText(/remember/i)).not.toBeInTheDocument()
  })
})

describe('DeployDoneView Telegram', () => {
  it('says when Telegram was not told where the agent is, and why', () => {
    renderDone(null, false, 'Unauthorized')
    expect(screen.getByRole('note')).toHaveTextContent('Telegram was not told where to send messages')
    expect(screen.getByRole('note')).toHaveTextContent('Unauthorized')
  })

  it('says nothing about Telegram when it was told', () => {
    renderDone(null)
    expect(screen.queryByRole('note')).not.toBeInTheDocument()
  })
})
