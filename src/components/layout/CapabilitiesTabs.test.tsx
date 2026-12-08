import { render, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { MemoryRouter } from 'react-router-dom'
import { LocaleRoot } from '@/i18n/LocaleRoot'
import { setLocale } from '@/i18n/locale'
import { dictionaries } from '@/i18n/messages'
import { CapabilitiesTabs } from './CapabilitiesTabs'

function renderTabs(active: 'plugins' | 'skills' | 'knowledge' | 'connections') {
  return render(
    <LocaleRoot>
      <MemoryRouter>
        <CapabilitiesTabs active={active} />
      </MemoryRouter>
    </LocaleRoot>,
  )
}

describe('CapabilitiesTabs', () => {
  beforeEach(() => setLocale('en'))

  it('names the area above the tabs, in both languages', () => {
    renderTabs('plugins')
    expect(screen.getByText('Capabilities', { selector: 'p' })).toBeInTheDocument()
    expect(dictionaries.id.shell.nav.capabilities).toBe('Kemampuan')
  })

  it('marks only the open tab as the current page and underlines it in the accent', () => {
    renderTabs('skills')
    const tabs = within(screen.getByRole('navigation', { name: 'Capabilities' }))
    const links = tabs.getAllByRole('link')
    expect(links.map((link) => link.textContent)).toEqual(['Plugins', 'Skills', 'Knowledge', 'Connections'])
    expect(links.filter((link) => link.getAttribute('aria-current') === 'page').map((link) => link.textContent)).toEqual(['Skills'])
    expect(tabs.getByRole('link', { name: 'Skills' })).toHaveClass('border-teal')
    expect(tabs.getByRole('link', { name: 'Plugins' })).toHaveClass('border-transparent')
  })

  it('can be walked with the keyboard: Tab moves from one tab to the next, in order', async () => {
    const user = userEvent.setup()
    renderTabs('plugins')
    const links = within(screen.getByRole('navigation')).getAllByRole('link')
    expect(links).toHaveLength(4)
    for (const link of links) {
      await user.tab()
      expect(link).toHaveFocus()
    }
  })
})
