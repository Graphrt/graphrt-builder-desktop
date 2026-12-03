import { parseTeamInvites, parseTeamMembers, parseTeamSecrets } from '../adminTeam'

describe('parseTeamInvites', () => {
  it('reads what owners see of an invite', () => {
    expect(parseTeamInvites({ invites: [{ id: 'inv_1', role: 'viewer', email: null, max_uses: 20, uses: 3, expires_ms: 99, created_ms: 1, created_by: 'acct_1' }] })).toEqual([
      { id: 'inv_1', role: 'viewer', email: null, maxUses: 20, uses: 3, expiresMs: 99, createdMs: 1, createdBy: 'acct_1' },
    ])
  })

  it('drops invites without an id and answers an empty list for anything else', () => {
    expect(parseTeamInvites({ invites: [{ role: 'viewer' }] })).toEqual([])
    expect(parseTeamInvites(null)).toEqual([])
  })
})

describe('parseTeamSecrets', () => {
  it('reads name, who and when, and never a value', () => {
    const secrets = parseTeamSecrets({ secrets: [{ name: 'API_KEY', updated_ms: 5, updated_by: 'Ana', value: 'sk-secret' }], can_set: true })
    expect(secrets).toEqual([{ name: 'API_KEY', updatedMs: 5, updatedBy: 'Ana' }])
    expect(JSON.stringify(secrets)).not.toContain('sk-secret')
  })
})

describe('parseTeamMembers', () => {
  it('reads the team, who is asking and the people', () => {
    const team = parseTeamMembers({ workspaceName: 'Insignia', me: { id: 'acct_1' }, members: [{ id: 'acct_1', name: 'Ana', email: 'ana@acme.test', color: '#111111', role: 'owner' }, { name: 'no id' }] })
    expect(team).toEqual({ workspaceName: 'Insignia', meId: 'acct_1', members: [{ id: 'acct_1', name: 'Ana', email: 'ana@acme.test', color: '#111111', role: 'owner' }] })
  })

  it('falls back to the email as the name and viewer as the role', () => {
    expect(parseTeamMembers({ members: [{ id: 'acct_2', email: 'b@acme.test', role: 'guest' }] }).members[0]).toMatchObject({ name: 'b@acme.test', role: 'viewer' })
  })
})
