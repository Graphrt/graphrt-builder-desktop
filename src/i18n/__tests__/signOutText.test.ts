import { dictionaries } from '../messages'

describe('sign out confirmation', () => {
  it('says one agent "stays" online and several "stay" online', () => {
    expect(dictionaries.en.deploy.stayOnlineNoUpdates('Coffee Shop Help Desk Assistant', 1)).toBe(
      "Coffee Shop Help Desk Assistant stays online but can't be updated afterwards.",
    )
    expect(dictionaries.en.deploy.stayOnlineNoUpdates('Ana and Budi', 2)).toBe("Ana and Budi stay online but can't be updated afterwards.")
  })

  it('reads the same for one or several agents in Indonesian', () => {
    expect(dictionaries.id.deploy.stayOnlineNoUpdates('Asisten Kopi', 1)).toBe('Asisten Kopi tetap online tapi tidak bisa diperbarui lagi setelahnya.')
    expect(dictionaries.id.deploy.stayOnlineNoUpdates('Ana dan Budi', 2)).toBe('Ana dan Budi tetap online tapi tidak bisa diperbarui lagi setelahnya.')
  })
})
