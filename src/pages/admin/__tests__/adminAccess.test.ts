import type { CollabMember, CollabRole } from '@/api/collabTypes'
import { planMemberChange } from '../adminAccess'

function member(id: string, role: CollabRole): CollabMember {
  return { id, name: id, color: '#2DD4BF', role }
}

describe('planMemberChange', () => {
  const ana = member('acct_ana', 'owner')
  const budi = member('acct_budi', 'operator')
  const citra = member('acct_citra', 'viewer')

  it('does nothing when the role stays', () => {
    expect(planMemberChange([ana, budi], budi, 'operator', ana.id)).toEqual({ kind: 'none' })
  })

  it('changes between viewer and operator, and up to owner, at once', () => {
    expect(planMemberChange([ana, budi, citra], budi, 'viewer', ana.id)).toEqual({ kind: 'direct' })
    expect(planMemberChange([ana, budi, citra], citra, 'owner', ana.id)).toEqual({ kind: 'direct' })
  })

  it('asks before removing someone', () => {
    expect(planMemberChange([ana, budi], budi, null, ana.id)).toEqual({ kind: 'confirm', isSelf: false })
  })

  it('asks before demoting one of two owners, and says when it is the person themselves', () => {
    const second = member('acct_dewi', 'owner')
    expect(planMemberChange([ana, second], second, 'operator', ana.id)).toEqual({ kind: 'confirm', isSelf: false })
    expect(planMemberChange([ana, second], ana, 'viewer', ana.id)).toEqual({ kind: 'confirm', isSelf: true })
  })

  it('never leaves the team without an owner', () => {
    expect(planMemberChange([ana, budi], ana, 'operator', ana.id)).toEqual({ kind: 'last-owner' })
    expect(planMemberChange([ana, budi], ana, null, ana.id)).toEqual({ kind: 'last-owner' })
  })
})
