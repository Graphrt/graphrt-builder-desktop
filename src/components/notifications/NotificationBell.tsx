import { useEffect, useId, useRef, useState, type KeyboardEvent } from 'react'
import { createPortal } from 'react-dom'
import { Link, useNavigate } from 'react-router-dom'
import type { AppNotification, NotificationSeverity } from '@/api/notificationTypes'
import { Icon, joinClassNames } from '@/components/ui'
import { useNotificationCenter } from '@/hooks/useNotifications'
import { useT } from '@/i18n'
import { formatTimeAgo } from '@/lib/relativeTime'
import { pathForNotificationTarget, settingsSectionParam } from '@/lib/notificationTarget'
import { routePaths } from '@/routes'

const severityDotClassNames: Record<NotificationSeverity, string> = {
  info: 'bg-brand',
  success: 'bg-ok',
  warning: 'bg-amber',
  error: 'bg-danger',
}

interface PanelPosition {
  top: number
  left: number
}

const PANEL_WIDTH = 380
const PANEL_MARGIN = 12

/** Puts the panel under the button, and inside the window. */
function positionPanel(button: HTMLElement): PanelPosition {
  const rect = button.getBoundingClientRect()
  const maxLeft = Math.max(PANEL_MARGIN, window.innerWidth - PANEL_WIDTH - PANEL_MARGIN)
  return { top: rect.bottom + 8, left: Math.min(Math.max(PANEL_MARGIN, rect.left), maxLeft) }
}

interface NotificationRowProps {
  notification: AppNotification
  onOpen: (notification: AppNotification) => void
}

function NotificationRow({ notification, onOpen }: NotificationRowProps) {
  const t = useT().notifications
  const timeAgo = formatTimeAgo(notification.createdAt)
  return (
    <li>
      <button
        type="button"
        onClick={() => onOpen(notification)}
        className={joinClassNames(
          'box-border flex w-full cursor-pointer items-start gap-3 border-0 bg-transparent px-4 py-3 text-left font-[inherit] hover:bg-canvas',
          !notification.isRead && 'bg-brand-tint',
        )}
      >
        <span aria-hidden="true" className={joinClassNames('mt-1.5 size-2 shrink-0 rounded-full', notification.isRead ? 'bg-line' : severityDotClassNames[notification.severity])} />
        <span className="flex min-w-0 flex-1 flex-col gap-0.5">
          <span className={joinClassNames('text-[13px] leading-snug text-ink', !notification.isRead && 'font-semibold')}>
            {!notification.isRead && <span className="sr-only">{t.unread}: </span>}
            {notification.title}
          </span>
          {notification.body && <span className="line-clamp-2 text-[12px] leading-snug text-body">{notification.body}</span>}
          <span className="text-[11px] text-muted">{timeAgo || t.justNow}</span>
        </span>
      </button>
    </li>
  )
}

/**
 * The bell: a red dot while something is unread (the number is in its label, its tooltip and the
 * panel, so a large count never covers the bell), and a panel with the notifications. Clicking one
 * marks it read and opens what it is about. Rendered in the sidebar of every screen.
 */
export function NotificationBell() {
  const t = useT().notifications
  const navigate = useNavigate()
  const [isOpen, setIsOpen] = useState(false)
  const [position, setPosition] = useState<PanelPosition | null>(null)
  const buttonRef = useRef<HTMLButtonElement>(null)
  const panelRef = useRef<HTMLDivElement>(null)
  const panelId = useId()
  const { unreadCount, notifications, loadError, reload, markRead, markAllRead, clearRead } = useNotificationCenter(isOpen)

  useEffect(() => {
    if (!isOpen) return
    const reposition = () => buttonRef.current && setPosition(positionPanel(buttonRef.current))
    reposition()
    const closeOnOutsideClick = (event: MouseEvent) => {
      const target = event.target as Node
      if (panelRef.current?.contains(target) || buttonRef.current?.contains(target)) return
      setIsOpen(false)
    }
    document.addEventListener('mousedown', closeOnOutsideClick)
    window.addEventListener('resize', reposition)
    return () => {
      document.removeEventListener('mousedown', closeOnOutsideClick)
      window.removeEventListener('resize', reposition)
    }
  }, [isOpen])

  function close(): void {
    setIsOpen(false)
    buttonRef.current?.focus()
  }

  function onPanelKeyDown(event: KeyboardEvent): void {
    if (event.key === 'Escape') close()
  }

  function open(notification: AppNotification): void {
    if (!notification.isRead) void markRead(notification.id)
    setIsOpen(false)
    const path = pathForNotificationTarget(notification.target)
    if (path) navigate(path)
  }

  const hasRead = notifications?.some((notification) => notification.isRead) ?? false
  return (
    <>
      <button
        ref={buttonRef}
        type="button"
        aria-label={t.bellLabel(unreadCount)}
        title={t.bellLabel(unreadCount)}
        aria-expanded={isOpen}
        aria-controls={isOpen ? panelId : undefined}
        onClick={() => setIsOpen((wasOpen) => !wasOpen)}
        className="relative flex size-9 shrink-0 cursor-pointer items-center justify-center rounded-lg border-0 bg-transparent text-body outline-offset-[-2px] hover:bg-selected focus-visible:outline-2 focus-visible:outline-brand max-md:size-10 pointer-coarse:size-10"
      >
        <Icon name="bell" size={18} />
        {unreadCount > 0 && <span aria-hidden="true" data-testid="unread-dot" className="absolute right-[9px] top-[8px] size-2 rounded-full bg-danger ring-2 ring-canvas" />}
      </button>
      {isOpen &&
        position &&
        createPortal(
          <div
            ref={panelRef}
            id={panelId}
            role="dialog"
            aria-label={t.panelTitle}
            onKeyDown={onPanelKeyDown}
            style={{ top: position.top, left: position.left, width: PANEL_WIDTH }}
            className="fixed z-50 box-border flex max-h-[min(560px,calc(100vh-96px))] max-w-[calc(100vw-24px)] flex-col overflow-hidden rounded-2xl border border-line bg-surface text-[14px] text-ink shadow-[0_12px_32px_rgba(0,0,0,0.18)]"
          >
            <div className="flex items-center justify-between gap-2 border-0 border-b border-solid border-line px-4 py-3">
              <span className="flex min-w-0 items-baseline gap-2">
                <b className="text-[14px] font-semibold">{t.panelTitle}</b>
                {unreadCount > 0 && <span className="text-[12px] tabular-nums text-muted">{t.unreadCount(unreadCount)}</span>}
              </span>
              <button
                type="button"
                disabled={unreadCount === 0}
                onClick={() => void markAllRead()}
                className="cursor-pointer border-0 bg-transparent p-0 text-[12px] font-medium text-brand underline-offset-2 hover:underline disabled:cursor-default disabled:text-muted disabled:no-underline"
              >
                {t.markAllRead}
              </button>
            </div>
            <div className="min-h-0 flex-1 overflow-y-auto">
              {notifications === null && !loadError && <p className="m-0 px-4 py-6 text-[13px] text-muted">{t.loading}</p>}
              {loadError && (
                <div role="alert" className="flex flex-col items-start gap-2 px-4 py-6 text-[13px] text-danger">
                  <span>{t.couldNotLoad}</span>
                  <button type="button" onClick={() => void reload()} className="cursor-pointer border-0 bg-transparent p-0 text-[12px] font-medium text-brand underline">
                    {t.retry}
                  </button>
                </div>
              )}
              {notifications && notifications.length === 0 && <p className="m-0 px-4 py-6 text-[13px] leading-normal text-muted">{t.empty}</p>}
              {notifications && notifications.length > 0 && (
                <ul className="m-0 flex list-none flex-col p-0">
                  {notifications.map((notification) => (
                    <NotificationRow key={notification.id} notification={notification} onOpen={open} />
                  ))}
                </ul>
              )}
            </div>
            <div className="flex items-center justify-between gap-2 border-0 border-t border-solid border-line px-4 py-2.5 text-[12px]">
              <Link to={`${routePaths.settings}?${settingsSectionParam}=notifications`} onClick={() => setIsOpen(false)} className="font-medium text-brand">
                {t.settingsLink}
              </Link>
              {hasRead && (
                <button type="button" onClick={() => void clearRead()} className="cursor-pointer border-0 bg-transparent p-0 text-[12px] text-muted underline-offset-2 hover:underline">
                  {t.clearRead}
                </button>
              )}
            </div>
          </div>,
          document.body,
        )}
    </>
  )
}
