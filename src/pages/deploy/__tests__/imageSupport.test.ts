import { describeImageFeatures, imageGraphrtVersion, imageSupport } from '../imageSupport'

describe('server image support', () => {
  const needs = { features: ['helpers', 'spending_limit'] as const, version: '0.6.5' }

  it('reads the graphrt version a tag names', () => {
    expect(imageGraphrtVersion('ghcr.io/graphrt/graphrt:0.6.5')).toBe('0.6.5')
    expect(imageGraphrtVersion('you/graphrt:v0.6.4-custom')).toBe('0.6.4')
    expect(imageGraphrtVersion('localhost:5000/graphrt:0.7.0@sha256:abc')).toBe('0.7.0')
    expect(imageGraphrtVersion('registry.fly.io/shop:e2e188')).toBeNull()
    expect(imageGraphrtVersion('localhost:5000/graphrt')).toBeNull()
  })

  it('tells an image too old from one it cannot read', () => {
    const asked = { ...needs, features: [...needs.features] }
    expect(imageSupport('', asked)).toEqual({ kind: 'fine' })
    expect(imageSupport('ghcr.io/graphrt/graphrt:0.6.5', asked)).toEqual({ kind: 'fine' })
    expect(imageSupport('ghcr.io/graphrt/graphrt:0.6.4', asked)).toEqual({ kind: 'too_old', version: '0.6.4' })
    expect(imageSupport('registry.fly.io/shop:e2e188', asked)).toEqual({ kind: 'unknown' })
    expect(imageSupport('you/graphrt:0.6.4_custom', asked)).toEqual({ kind: 'too_old', version: '0.6.4' })
    expect(imageSupport('you/graphrt:v0.6.4rc1', asked)).toEqual({ kind: 'too_old', version: '0.6.4' })
    expect(imageSupport('ghcr.io/graphrt/graphrt:0.6.5-rc.1', asked)).toEqual({ kind: 'unknown' })
    expect(imageSupport('ghcr.io/graphrt/graphrt:0.7.0', { features: ['helpers'], version: '0.7.0-rc.1' })).toEqual({ kind: 'fine' })
    expect(imageSupport('ghcr.io/graphrt/graphrt:0.6.0', { features: [], version: '0.6.5' })).toEqual({ kind: 'fine' })
    expect(describeImageFeatures(['helpers', 'spending_limit', 'memory'])).toBe('its helper agents, its spending limit and its memory')
    // graphrt's own image without a version is graphrt's own.
    expect(imageSupport('ghcr.io/graphrt/graphrt', asked)).toEqual({ kind: 'fine' })
    expect(imageSupport('ghcr.io/graphrt/graphrt:latest', asked)).toEqual({ kind: 'fine' })
  })
})
