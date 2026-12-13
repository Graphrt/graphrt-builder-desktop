import { isProfileName, parseSites, siteOfAddress, sitesProblem } from './sites'

describe('sites of a recording', () => {
  it('takes the site out of a web address and nothing else', () => {
    expect(siteOfAddress(' https://Tugas.Example.com/board?x=1 ')).toBe('tugas.example.com')
    for (const bad of ['', 'tugas.example.com', 'file:///etc/passwd', 'javascript:alert(1)', 'ftp://a.example.com']) {
      expect(siteOfAddress(bad), bad).toBeNull()
    }
  })

  it('reads one site per line or comma, lower case, without repeats', () => {
    expect(parseSites('A.example.com\n b.example.com, a.example.com\n\n')).toEqual(['a.example.com', 'b.example.com'])
  })

  it('accepts a list that covers the start site, and an empty list', () => {
    expect(sitesProblem('https://tugas.example.com/', [])).toBeNull()
    expect(sitesProblem('https://tugas.example.com/', ['tugas.example.com', '*.cdn.example.net'])).toBeNull()
    expect(sitesProblem('https://tugas.example.com/', ['*.example.com'])).toBeNull()
  })

  it('refuses a list that leaves out the start site, a wildcard for the bare name, and non-names', () => {
    expect(sitesProblem('https://tugas.example.com/', ['other.example.com'])).toBe('missing_start_site')
    expect(sitesProblem('https://example.com/', ['*.example.com'])).toBe('missing_start_site')
    for (const bad of ['a.example.com/path', 'localhost', '*', 'https://a.example.com', 'a b.example.com', '-a.example.com']) {
      expect(sitesProblem('', [bad]), bad).toBe('not_a_site')
    }
    expect(sitesProblem('', Array.from({ length: 11 }, (_, index) => `s${index}.example.com`))).toBe('too_many')
  })

  it('names a saved login with lower-case letters, digits and dashes', () => {
    expect(isProfileName('dashboard-tugas')).toBe(true)
    for (const bad of ['', 'Dashboard', 'a b', 'a_b', 'x'.repeat(41)]) expect(isProfileName(bad), bad).toBe(false)
  })
})
