import { readBuildRequest } from './buildRequestState'

describe('readBuildRequest', () => {
  it('keeps example file paths of the request', () => {
    expect(readBuildRequest({ buildRequest: { description: 'Report', kind: 'task', exampleFiles: ['/data/a.csv'] } })).toEqual({
      description: 'Report',
      kind: 'task',
      exampleFiles: ['/data/a.csv'],
    })
  })

  it('leaves out empty or malformed example files', () => {
    expect(readBuildRequest({ buildRequest: { description: 'Report', kind: null, exampleFiles: [] } })).toEqual({ description: 'Report', kind: null })
    expect(readBuildRequest({ buildRequest: { description: 'Report', kind: 'task', exampleFiles: [3] } })).toEqual({ description: 'Report', kind: 'task' })
  })

  it('refuses a state without a description', () => {
    expect(readBuildRequest({ buildRequest: { kind: 'task' } })).toBeNull()
    expect(readBuildRequest(null)).toBeNull()
  })
})
