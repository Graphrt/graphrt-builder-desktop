import type { LoginCheck } from '@/api/browserRecorderTypes'
import { Button, Icon, Spinner } from '@/components/ui'
import { useT } from '@/i18n'
import { Notice } from './Notice'

/** The browser window is open on the login page; the person logs in, closes it and says so. */
export function LoginStep({
  checking,
  lastCheck,
  failure,
  onDone,
  onCancel,
}: {
  checking: boolean
  lastCheck: Exclude<LoginCheck, 'recording'> | null
  failure: string | null
  onDone: () => void
  onCancel: () => void
}) {
  const t = useT().browserRecorder
  return (
    <section className="flex flex-col gap-4" aria-labelledby="login-window-title">
      <h2 id="login-window-title" className="m-0 text-[20px] font-semibold tracking-[-0.2px]">
        {t.loginWindowTitle}
      </h2>
      <p className="m-0 max-w-[70ch] leading-normal text-body">{t.loginWindowBody}</p>
      {lastCheck === 'window_open' && <Notice tone="info" role="status">{t.loginWindowOpen}</Notice>}
      {lastCheck === 'not_saved' && <Notice tone="error">{t.loginNotSaved}</Notice>}
      {failure && <Notice tone="error">{failure}</Notice>}
      <div className="flex flex-wrap items-center gap-2">
        <Button onClick={onDone} disabled={checking}>
          {checking ? <Spinner /> : <Icon name="check" size={16} />}
          {checking ? t.loginChecking : t.loginDone}
        </Button>
        <Button variant="ghost" onClick={onCancel} disabled={checking}>
          {t.discard}
        </Button>
      </div>
    </section>
  )
}
