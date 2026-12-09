import { useSyncExternalStore } from 'react'
import type { UploadProgress } from '@/host/types'

/**
 * The upload in progress in this page (Studio sends large files in pieces), for one notice on the
 * screen that started it. Nothing is stored: the bar goes away when the upload ends.
 */

let current: UploadProgress | null = null
const listeners = new Set<() => void>()

/** Sets the progress, or clears it with null. */
export function reportUploadProgress(progress: UploadProgress | null): void {
  current = progress
  for (const listener of listeners) listener()
}

function subscribe(listener: () => void): () => void {
  listeners.add(listener)
  return () => listeners.delete(listener)
}

/** The upload in progress, or null. */
export function useUploadProgress(): UploadProgress | null {
  return useSyncExternalStore(subscribe, () => current, () => null)
}

/** 0 to 100: how much of all the bytes has gone up. */
export function uploadPercent(progress: UploadProgress): number {
  return progress.totalBytes <= 0 ? 100 : Math.min(100, Math.floor((progress.sentBytes * 100) / progress.totalBytes))
}
