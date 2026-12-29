import { screenRoutePaths } from '@/App'
import { screenPatterns } from '@/routes'
import { isReportLink, isScreenPattern, percentEncode, reportFormUrl, screenPattern, studioReportFields } from '../reportProblem'

describe('screenPattern', () => {
  it('knows every screen App.tsx draws', () => {
    expect([...screenPatterns].sort()).toEqual([...screenRoutePaths].sort())
    for (const pattern of screenPatterns) expect(isScreenPattern(pattern), pattern).toBe(true)
  })

  it('turns an address into the pattern of its screen, without ids or the query', () => {
    expect(screenPattern('/agents/invoice-for-pt-maju-jaya/test-result')).toBe('/agents/:agentId/test-result')
    expect(screenPattern('/agents/abc/test?runId=run-7f3a')).toBe('/agents/:agentId/test')
    expect(screenPattern('/knowledge/kb_123')).toBe('/knowledge/:knowledgeBaseId')
    expect(screenPattern('/plugins/publisher/acme')).toBe('/plugins/publisher/:publisherSlug')
    expect(screenPattern('/plugins/whatsapp-web')).toBe('/plugins/:pluginName')
    expect(screenPattern('/connections/secrets')).toBe('/connections/:connectionsTab')
    expect(screenPattern('/runs/problems')).toBe('/runs/problems')
    expect(screenPattern('/settings')).toBe('/settings')
    expect(screenPattern('')).toBe('/')
  })

  it('says nothing about an address that is not a screen', () => {
    expect(screenPattern('/Users/budi/Documents')).toBeNull()
    expect(screenPattern('/agents/a/b/c/d')).toBeNull()
  })
})

describe('isScreenPattern', () => {
  it('takes lowercase words and :parameters only, like the Rust side', () => {
    for (const ok of ['/', '/home', '/agents/:agentId/connect-whatsapp']) expect(isScreenPattern(ok), ok).toBe(true)
    for (const refused of ['home', '/Users/jane', '/a b', '/agents/x?y', '/agents//x', '/sk-proj-abcdef0123456789abcdef', '/jane@example.com', `/${'a/'.repeat(61)}`]) {
      expect(isScreenPattern(refused), refused).toBe(false)
    }
  })
})

describe('the links', () => {
  it('encode like the Rust side (the same link as its test)', () => {
    expect(
      reportFormUrl([
        { key: 'produk', value: 'desktop' },
        { key: 'versi', value: '0.4.13' },
        { key: 'sistem', value: 'Linux' },
        { key: 'arsitektur', value: 'x86_64' },
        { key: 'layar', value: '/agents/:agentId/test-result' },
      ]),
    ).toBe('https://console.graphrt.com/report#produk=desktop&versi=0.4.13&sistem=Linux&arsitektur=x86_64&layar=%2Fagents%2F%3AagentId%2Ftest-result')
    expect(percentEncode('a b&c=d/é~')).toBe('a%20b%26c%3Dd%2F%C3%A9~')
  })

  it('give Studio only the product and a checked screen', () => {
    expect(studioReportFields({ screen: '/runs', crashReportId: '20261226T081500123Z-0a1b2c3d' })).toEqual([
      { key: 'produk', value: 'studio' },
      { key: 'layar', value: '/runs' },
    ])
    expect(studioReportFields({ screen: '/Users/budi' })).toEqual([{ key: 'produk', value: 'studio' }])
  })

  it('open only the form or the support address', () => {
    expect(isReportLink('https://console.graphrt.com/report#produk=studio')).toBe(true)
    expect(isReportLink('mailto:hello@graphrt.com?subject=x')).toBe(true)
    for (const refused of ['https://console.graphrt.com/report?x', 'https://console.graphrt.com.evil.example/report#x', 'mailto:someone@example.com?x', 'javascript:alert(1)']) {
      expect(isReportLink(refused), refused).toBe(false)
    }
  })
})
