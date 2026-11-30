import type { ImageFeature, ImageNeeds } from '@/api/deployTypes'
import { messages } from '@/i18n'

/** Whether a chosen server image can run what the agent file needs (mirrors `image_support` in `src-tauri/src/deploy`). */
export type ImageSupport = { kind: 'fine' } | { kind: 'too_old'; version: string } | { kind: 'unknown' }

interface TaggedVersion {
  numbers: [number, number, number]
  /** A pre-release of that version (`-rc`, `-alpha`, `-beta`, `-pre`), which comes before it. */
  preRelease: boolean
}

/** A graphrt version as a tag or a pin writes it: an optional `v`, three numbers, then any suffix (mirrors `tagged_version`). */
function taggedVersion(text: string): TaggedVersion | null {
  const match = /^v?(\d+)\.(\d+)\.(\d+)(.*)$/.exec(text)
  if (!match) return null
  const suffix = (match[4] ?? '').toLowerCase()
  return {
    numbers: [Number(match[1]), Number(match[2]), Number(match[3])],
    preRelease: ['-rc', '-alpha', '-beta', '-pre'].some((word) => suffix.startsWith(word)),
  }
}

/** The tag of a server image: what follows the last `:` of its name when no `/` follows it, without a digest. */
function imageTag(image: string): string | null {
  const withoutDigest = image.split('@')[0] ?? image
  const colon = withoutDigest.lastIndexOf(':')
  if (colon <= 0) return null
  const tag = withoutDigest.slice(colon + 1)
  return tag.includes('/') ? null : tag
}

/**
 * The graphrt version a server image's tag names, or null when it names none.
 *
 * @example
 * imageGraphrtVersion('ghcr.io/graphrt/graphrt:0.6.5') // '0.6.5'
 * imageGraphrtVersion('registry.fly.io/shop:e2e188') // null
 */
export function imageGraphrtVersion(image: string): string | null {
  const tag = imageTag(image)
  const version = tag === null ? null : taggedVersion(tag)
  return version ? version.numbers.join('.') : null
}

/** graphrt's own image named without a version (`ghcr.io/graphrt/graphrt`, `:latest`). */
function isGraphrtsOwnLatest(image: string): boolean {
  const name = image.split('@')[0] ?? image
  return name === 'ghcr.io/graphrt/graphrt' || name === 'ghcr.io/graphrt/graphrt:latest'
}

function compare(left: [number, number, number], right: [number, number, number]): number {
  for (let index = 0; index < 3; index += 1) {
    if (left[index] !== right[index]) return left[index] - right[index]
  }
  return 0
}

/** Whether `image` (empty: graphrt's own) runs what `needs` asks (mirrors `image_support`). */
export function imageSupport(image: string, needs: ImageNeeds): ImageSupport {
  const chosen = image.trim()
  if (!chosen || needs.features.length === 0 || isGraphrtsOwnLatest(chosen)) return { kind: 'fine' }
  const required = needs.version === null ? null : taggedVersion(needs.version)
  if (!required) return { kind: 'fine' }
  const tag = imageTag(chosen)
  const found = tag === null ? null : taggedVersion(tag)
  if (!found) return { kind: 'unknown' }
  const order = compare(found.numbers, required.numbers)
  if (order < 0) return { kind: 'too_old', version: found.numbers.join('.') }
  if (order === 0 && found.preRelease && !required.preRelease) return { kind: 'unknown' }
  return { kind: 'fine' }
}

/** The abilities in plain words: "its helper agents, its spending limit and its memory". */
export function describeImageFeatures(features: ImageFeature[]): string {
  return messages().common.joinAnd(features.map((feature) => messages().abilities.online.imageFeatures[feature]))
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
