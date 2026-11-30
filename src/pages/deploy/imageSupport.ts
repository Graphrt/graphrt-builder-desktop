import type { ImageFeature, ImageNeeds } from '@/api/deployTypes'
import { messages } from '@/i18n'

/** Whether a chosen server image can run what the agent file needs (mirrors `image_support` in `src-tauri/src/deploy`). */
export type ImageSupport = { kind: 'fine' } | { kind: 'too_old'; version: string } | { kind: 'unknown' }

/**
 * The graphrt version a server image's tag names, or null when it names none.
 *
 * @example
 * imageGraphrtVersion('ghcr.io/graphrt/graphrt:0.6.5') // '0.6.5'
 * imageGraphrtVersion('registry.fly.io/shop:e2e188') // null
 */
export function imageGraphrtVersion(image: string): string | null {
  const withoutDigest = image.split('@')[0] ?? image
  const colon = withoutDigest.lastIndexOf(':')
  if (colon <= 0) return null
  const tag = withoutDigest.slice(colon + 1)
  if (tag.includes('/')) return null
  const match = /^v?(\d+)\.(\d+)\.(\d+)/.exec(tag)
  return match ? `${Number(match[1])}.${Number(match[2])}.${Number(match[3])}` : null
}

function versionNumbers(version: string): [number, number, number] | null {
  const match = /^v?(\d+)\.(\d+)\.(\d+)/.exec(version)
  return match ? [Number(match[1]), Number(match[2]), Number(match[3])] : null
}

function isOlder(version: string, than: string): boolean {
  const left = versionNumbers(version)
  const right = versionNumbers(than)
  if (!left || !right) return false
  for (let index = 0; index < 3; index += 1) {
    if (left[index] !== right[index]) return left[index] < right[index]
  }
  return false
}

/** Whether `image` (empty: graphrt's own) runs what `needs` asks. */
export function imageSupport(image: string, needs: ImageNeeds): ImageSupport {
  const chosen = image.trim()
  if (!chosen || needs.version === null || needs.features.length === 0) return { kind: 'fine' }
  const version = imageGraphrtVersion(chosen)
  if (version === null) return { kind: 'unknown' }
  return isOlder(version, needs.version) ? { kind: 'too_old', version } : { kind: 'fine' }
}

/** The abilities in plain words: "its helper agents, its spending limit and what it remembers". */
export function describeImageFeatures(features: ImageFeature[]): string {
  const words = features.map((feature) => messages().abilities.online.imageFeatures[feature])
  if (words.length <= 1) return words.join('')
  const and = messages().abilities.online.and
  return `${words.slice(0, -1).join(', ')} ${and} ${words[words.length - 1]}`
}

/** The sentence Review shows for a server image that cannot (or may not) run the agent; null when it can. */
export function describeImageSupport(support: ImageSupport, needs: ImageNeeds): string | null {
  const t = messages().abilities.online
  const features = describeImageFeatures(needs.features)
  const needed = needs.version ?? ''
  if (support.kind === 'too_old') return t.imageTooOld(support.version, features, needed)
  if (support.kind === 'unknown') return t.imageUnknown(features, needed)
  return null
}
