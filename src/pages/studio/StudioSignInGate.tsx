import { useCallback, useEffect, useState, type CSSProperties, type ReactNode } from 'react'
import { LanguageToggle } from '@/components/LanguageToggle'
import { Button, LogoLockup, buttonClassNames } from '@/components/ui'
import { getHost } from '@/host'
import { fetchStudioSession, onStudioSignedOut, type StudioSession } from '@/host/webSession'
import { useT } from '@/i18n'
import { toError } from '@/lib/errors'
import { StudioSignInPreview } from './StudioSignInPreview'

type GateState = { kind: 'checking' } | { kind: 'signedIn' } | { kind: 'signedOut'; loginUrl: string; sessionEnded: boolean } | { kind: 'unreachable'; reason: string }

function stateOf(session: StudioSession): GateState {
  return session.signedIn ? { kind: 'signedIn' } : { kind: 'signedOut', loginUrl: session.loginUrl, sessionEnded: false }
}

/** The sign-in screens that show only a message (checking, server not reachable): logo, language switch, one card. */
function SignInFrame({ children }: { children: ReactNode }) {
  return (
    <div className="relative box-border flex min-h-screen w-full flex-col items-center justify-center gap-8 bg-canvas px-4 py-12 text-[14px] text-ink sm:px-6">
      <LanguageToggle className="absolute top-4 right-4 z-10 sm:top-6 sm:right-6" />
      <LogoLockup markSize={32} />
      <main className="box-border flex w-full max-w-[420px] flex-col items-center gap-4 rounded-2xl border border-line bg-surface px-6 py-8 text-center shadow-sm">
        {children}
      </main>
    </div>
  )
}

/** A small check mark in the brand teal, the bullet of the benefit list. */
function CheckMark() {
  return (
    <svg width="20" height="20" viewBox="0 0 20 20" aria-hidden="true" className="mt-0.5 shrink-0">
      <circle cx="10" cy="10" r="10" fill="var(--color-teal)" fillOpacity="0.18" />
      <path d="M6 10.4 8.7 13 14 7.4" fill="none" stroke="var(--color-brand)" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" />
    </svg>
  )
}

/** Why Studio, in three short points for someone who does not build software. */
function StudioPoints() {
  const t = useT().studio
  return (
    <section aria-labelledby="studio-about" className="flex w-full flex-col gap-4">
      <h2 id="studio-about" className="m-0 text-[12px] font-semibold tracking-[0.06em] text-muted uppercase">
        {t.signInAbout}
      </h2>
      <ul className="m-0 flex list-none flex-col gap-4 p-0">
        {t.signInPoints.map((point, index) => (
          <li key={point.title} className="signin-rise flex gap-3" style={{ '--d': 6 + index } as CSSProperties}>
            <CheckMark />
            <div>
              <p className="m-0 text-[14px] font-semibold text-ink">{point.title}</p>
              <p className="m-0 mt-1 text-[13px] leading-normal text-body">{point.body}</p>
            </div>
          </li>
        ))}
      </ul>
    </section>
  )
}

/**
 * "Sign in with Google": goes to the server's sign-in, which comes back to the page signed in. From `lg` up the
 * screen is two full-height columns: the sign-in on the left and an animated product preview on the right. On a
 * phone it is one column: sign-in, the preview, then the points.
 */
export function StudioSignInPage({ loginUrl, sessionEnded }: { loginUrl: string; sessionEnded: boolean }) {
  const t = useT().studio
  return (
    <div className="relative box-border grid min-h-screen w-full bg-canvas text-[14px] text-ink lg:grid-cols-[minmax(520px,5fr)_7fr] lg:grid-rows-[1fr_auto]">
      <LanguageToggle className="absolute top-4 right-4 z-10 sm:top-6 sm:right-6" />
      <div className="box-border flex flex-col gap-10 px-6 py-8 sm:px-10 lg:col-start-1 lg:row-start-1 lg:px-14 lg:pt-10 lg:pb-0">
        <LogoLockup markSize={36} className="signin-rise" />
        <main className="flex w-full max-w-[460px] flex-col items-start gap-5 lg:my-auto lg:py-10">
          <h1 className="signin-rise m-0 text-[30px] leading-tight font-semibold tracking-[-0.5px] sm:text-[36px]" style={{ '--d': 1 } as CSSProperties}>
            {t.signInTitle}
          </h1>
          <p className="signin-rise m-0 text-[16px] leading-normal text-ink-2" style={{ '--d': 2 } as CSSProperties}>
            {t.signInBody}
          </p>
          {sessionEnded && (
            <p role="status" className="signin-rise m-0 text-[13px] text-amber-strong" style={{ '--d': 3 } as CSSProperties}>
              {t.sessionEnded}
            </p>
          )}
          <a href={loginUrl} className={`${buttonClassNames('primary', 'lg', 'w-full no-underline')} signin-rise`} style={{ '--d': 4 } as CSSProperties}>
            {t.signInWithGoogle}
          </a>
          <p className="signin-rise m-0 text-[13px] text-muted" style={{ '--d': 5 } as CSSProperties}>
            {t.signInHint}
          </p>
        </main>
      </div>
      <aside className="box-border flex min-h-[560px] flex-col border-t border-line bg-subtle lg:col-start-2 lg:row-span-2 lg:row-start-1 lg:min-h-screen lg:border-t-0 lg:border-l">
        <StudioSignInPreview className="flex-1" />
      </aside>
      <div className="box-border border-t border-line px-6 py-8 sm:px-10 lg:col-start-1 lg:row-start-2 lg:border-t-0 lg:px-14 lg:pt-8 lg:pb-10">
        <StudioPoints />
      </div>
    </div>
  )
}

/**
 * Graphrt Studio shows the app only to someone signed in. It asks the server (`GET /session`)
 * first, shows the sign-in page when nobody is, and comes back to it when the server ends the
 * session (a 401 from any request). The desktop app and the browser preview have no sign-in,
 * so they render the app straight away.
 */
export function StudioSignInGate({ children }: { children: ReactNode }) {
  const needsSignIn = getHost().kind === 'web'
  const t = useT().studio
  const [state, setState] = useState<GateState>(needsSignIn ? { kind: 'checking' } : { kind: 'signedIn' })

  const check = useCallback(() => {
    setState({ kind: 'checking' })
    fetchStudioSession()
      .then((session) => setState(stateOf(session)))
      .catch((error: unknown) => setState({ kind: 'unreachable', reason: toError(error).message }))
  }, [])

  useEffect(() => {
    if (!needsSignIn) return
    check()
    return onStudioSignedOut(() => {
      fetchStudioSession()
        .then((session) => setState(session.signedIn ? { kind: 'signedIn' } : { kind: 'signedOut', loginUrl: session.loginUrl, sessionEnded: true }))
        .catch((error: unknown) => setState({ kind: 'unreachable', reason: toError(error).message }))
    })
  }, [needsSignIn, check])

  switch (state.kind) {
    case 'signedIn':
      return <>{children}</>
    case 'checking':
      return (
        <SignInFrame>
          <p role="status" className="m-0 text-muted">
            {t.checkingSignIn}
          </p>
        </SignInFrame>
      )
    case 'signedOut':
      return <StudioSignInPage loginUrl={state.loginUrl} sessionEnded={state.sessionEnded} />
    case 'unreachable':
      return (
        <SignInFrame>
          <p role="alert" className="m-0 leading-normal text-danger">
            {t.couldNotReachServer(state.reason)}
          </p>
          <Button variant="secondary" onClick={check}>
            {t.tryAgain}
          </Button>
        </SignInFrame>
      )
  }
}
