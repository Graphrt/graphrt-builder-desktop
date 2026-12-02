import { useEffect, useRef } from 'react'
import { notifyAppUpdate, type UpdateNoticeStage } from '@/api/updates'
import type { UpdateStatus } from './updateContext'

/** Where the notices already shown are remembered, so a restart does not repeat them. */
const NOTIFIED_KEY = 'graphrt.updateNotice.notified'
/** Only the last few notices are kept. */
const REMEMBERED_NOTICES = 10

/**
 * The system notification a status calls for, or null: "is available" when an update was
 * found and is not downloading (automatic download off, or this copy cannot install it),
 * "is ready" once downloaded. A download that failed is not announced again.
 *
 * @param status - The update status (UpdateStatus)
 * @returns The version and stage to announce, or null ({ version: string; stage: UpdateNoticeStage } | null)
 */
export function updateNoticeFor(status: UpdateStatus): { version: string; stage: UpdateNoticeStage } | null {
  if (status.kind === 'ready') return { version: status.update.version, stage: 'ready' }
  if (status.kind === 'available' && status.downloadError === null) return { version: status.update.version, stage: 'available' }
  return null
}

function noticeKey(version: string, stage: UpdateNoticeStage): string {
  return `${version}:${stage}`
}

function readNotified(): string[] {
  try {
    const stored: unknown = JSON.parse(window.localStorage.getItem(NOTIFIED_KEY) ?? '[]')
    return Array.isArray(stored) ? stored.filter((entry): entry is string => typeof entry === 'string') : []
  } catch {
    return []
  }
}

function rememberNotified(key: string): void {
  try {
    const kept = readNotified().filter((entry) => entry !== key)
    window.localStorage.setItem(NOTIFIED_KEY, JSON.stringify([...kept, key].slice(-REMEMBERED_NOTICES)))
  } catch {
    // Storage blocked: the notice may come again after a restart, which is harmless.
  }
}

/**
 * Shows a system notification once per version and stage when an update is found or is
 * ready (the backend skips it when "A new graphrt version" is off in Settings >
 * Notifications). The in-app toast shows at the same time; the system notification is what
 * reaches the user while the window is hidden.
 *
 * @param status - The update status (UpdateStatus)
 */
export function useUpdateNotices(status: UpdateStatus): void {
  const notice = updateNoticeFor(status)
  const key = notice ? noticeKey(notice.version, notice.stage) : null
  // Announced in this session, also when storage is blocked.
  const notifiedRef = useRef(new Set<string>())
  useEffect(() => {
    if (!notice || key === null || notifiedRef.current.has(key) || readNotified().includes(key)) return
    notifiedRef.current.add(key)
    rememberNotified(key)
    notifyAppUpdate(notice.version, notice.stage).catch((notifyError: unknown) => console.warn('Could not show the update notification', notifyError))
    // `key` names the notice; the object is rebuilt on every render.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key])
}
