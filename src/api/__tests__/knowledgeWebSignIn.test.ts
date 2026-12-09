import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { setHostKindForTests } from '@/host'
import { webHost } from '@/host/web'
import { signInConnector } from '../knowledgeConnectors'

interface FakePopup {
  closed: boolean
  location: { href: string }
  close: () => void
}

function fakePopup(): FakePopup {
  const popup: FakePopup = { closed: false, location: { href: '' }, close: () => void (popup.closed = true) }
  return popup
}

let popup: FakePopup
let invoke: ReturnType<typeof vi.spyOn>

beforeEach(() => {
  setHostKindForTests('web')
  popup = fakePopup()
  vi.spyOn(window, 'open').mockReturnValue(popup as unknown as Window)
  invoke = vi.spyOn(webHost, 'invoke')
})

afterEach(() => {
  vi.restoreAllMocks()
  setHostKindForTests(null)
})

describe('signing in to Drive or SharePoint from Studio', () => {
  it('opens a window, sends it to the sign-in address and waits until the server says it is done', async () => {
    invoke.mockImplementation(async (command: string) => {
      if (command === 'start_knowledge_connector_web_sign_in') return { authorizationUrl: 'https://accounts.google.com/o?state=s1', state: 's1' }
      return invoke.mock.calls.filter(([name]) => name === 'wait_knowledge_connector_web_sign_in').length < 2
        ? { status: 'waiting' }
        : { status: 'done', signInId: 'signin_1', accountLabel: 'ayu@example.com' }
    })
    const result = await signInConnector('google', { clientId: 'app-1' })
    expect(result).toEqual({ signInId: 'signin_1', accountLabel: 'ayu@example.com' })
    expect(window.open).toHaveBeenCalledTimes(1)
    expect(popup.location.href).toBe('https://accounts.google.com/o?state=s1')
    expect(invoke).toHaveBeenCalledWith('start_knowledge_connector_web_sign_in', { provider: 'google', client: { clientId: 'app-1' } })
    expect(invoke).toHaveBeenCalledWith('wait_knowledge_connector_web_sign_in', { state: 's1', sliceSeconds: 25 })
    expect(popup.closed).toBe(true)
  })

  it('says so when the browser blocks the window', async () => {
    vi.mocked(window.open).mockReturnValue(null)
    await expect(signInConnector('google')).rejects.toMatchObject({ message: expect.stringContaining('blocked the sign-in window') })
    expect(invoke).not.toHaveBeenCalled()
  })

  it('gives the service refusal in words and closes the window', async () => {
    invoke.mockImplementation(async (command: string) =>
      command === 'start_knowledge_connector_web_sign_in' ? { authorizationUrl: 'https://login.example/auth', state: 's2' } : { status: 'failed', message: 'the sign-in was cancelled or refused' },
    )
    await expect(signInConnector('microsoft')).rejects.toMatchObject({ message: 'the sign-in was cancelled or refused' })
    expect(popup.closed).toBe(true)
  })

  it('stops after a short wait when the person closed the window without finishing', async () => {
    invoke.mockImplementation(async (command: string) => {
      if (command === 'start_knowledge_connector_web_sign_in') {
        popup.closed = true
        return { authorizationUrl: 'https://login.example/auth', state: 's3' }
      }
      return { status: 'waiting' }
    })
    await expect(signInConnector('google')).rejects.toMatchObject({ message: expect.stringContaining('took too long') })
    expect(invoke).toHaveBeenLastCalledWith('wait_knowledge_connector_web_sign_in', { state: 's3', sliceSeconds: 3 })
  })
})
