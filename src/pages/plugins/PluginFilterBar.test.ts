import { describe, expect, it } from 'vitest'
import { visiblePluginTabs } from './PluginFilterBar'

const noCounts = { all: 155, installed: 0, updates: 0, attention: 0 }

describe('visiblePluginTabs', () => {
  it('shows only All and Installed while Updates and Needs attention are empty', () => {
    expect(visiblePluginTabs(noCounts, 'all')).toEqual(['all', 'installed'])
  })

  it('shows Updates and Needs attention once they have something', () => {
    expect(visiblePluginTabs({ ...noCounts, updates: 2, attention: 1 }, 'all')).toEqual(['all', 'installed', 'updates', 'attention'])
  })

  it('keeps an empty tab that is open, so a link to it still shows where you are', () => {
    expect(visiblePluginTabs(noCounts, 'attention')).toEqual(['all', 'installed', 'attention'])
  })
})
