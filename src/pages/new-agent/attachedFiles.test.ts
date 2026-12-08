import { describe, expect, it } from 'vitest'
import { allowedRolesOf, fileFieldsOf, type AttachedFile } from './attachedFiles'

const file = (path: string, role: AttachedFile['role']): AttachedFile => ({
  path,
  role,
  isChosenByPerson: true,
  reason: null,
  allowed: allowedRolesOf(path),
  isChecking: false,
})

describe('the result the person wants', () => {
  it('goes to the build request next to the example input', () => {
    const fields = fileFieldsOf([file('/data/sales.csv', 'example'), file('/data/expected-report.csv', 'expected')])
    expect(fields).toEqual({ exampleFiles: ['/data/sales.csv'], expectedFiles: ['/data/expected-report.csv'] })
  })

  it('may be a table, a document, a deck or JSON, and JSON can be nothing else', () => {
    expect(allowedRolesOf('/a/report.xlsx')).toEqual(['example', 'knowledge', 'expected'])
    expect(allowedRolesOf('/a/report.docx')).toContain('expected')
    expect(allowedRolesOf('/a/report.json')).toEqual(['expected'])
    expect(allowedRolesOf('/a/old.xls')).toEqual(['example'])
  })
})
