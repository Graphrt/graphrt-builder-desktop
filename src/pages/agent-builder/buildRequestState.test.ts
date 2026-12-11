import { readBuildRequest } from './buildRequestState'

describe('readBuildRequest', () => {
  it('keeps example file paths of the request', () => {
    expect(readBuildRequest({ buildRequest: { description: 'Report', kind: 'task', exampleFiles: ['/data/a.csv'] } })).toEqual({
      description: 'Report',
      kind: 'task',
      exampleFiles: ['/data/a.csv'],
    })
  })

  it('keeps background and knowledge file paths of the request', () => {
    const buildRequest = { description: 'Answer', kind: 'task', contextFiles: ['/a/cv.pdf'], knowledgeFiles: ['/a/prices.xlsx', '/a/faq.md'], exampleFiles: [] }
    expect(readBuildRequest({ buildRequest })).toEqual({ description: 'Answer', kind: 'task', contextFiles: ['/a/cv.pdf'], knowledgeFiles: ['/a/prices.xlsx', '/a/faq.md'] })
  })

  it('leaves out empty or malformed example files', () => {
    expect(readBuildRequest({ buildRequest: { description: 'Report', kind: null, exampleFiles: [] } })).toEqual({ description: 'Report', kind: null })
    expect(readBuildRequest({ buildRequest: { description: 'Report', kind: 'task', exampleFiles: [3] } })).toEqual({ description: 'Report', kind: 'task' })
  })

  it('keeps the build mode the person picked, and leaves out an empty or malformed one', () => {
    expect(readBuildRequest({ buildRequest: { description: 'Report', kind: null, mode: 'economy' } })).toEqual({ description: 'Report', kind: null, mode: 'economy' })
    expect(readBuildRequest({ buildRequest: { description: 'Report', kind: null, mode: ' ' } })).toEqual({ description: 'Report', kind: null })
    expect(readBuildRequest({ buildRequest: { description: 'Report', kind: null, mode: 2 } })).toEqual({ description: 'Report', kind: null })
  })

  it('refuses a state without a description', () => {
    expect(readBuildRequest({ buildRequest: { kind: 'task' } })).toBeNull()
    expect(readBuildRequest(null)).toBeNull()
  })
})
