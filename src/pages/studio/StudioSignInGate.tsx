import { useCallback, useEffect, useState, type ReactNode } from 'react'
import { LanguageToggle } from '@/components/LanguageToggle'
import { Button, LogoLockup, buttonClassNames } from '@/components/ui'
import { getHost } from '@/host'
import { fetchStudioSession, onStudioSignedOut, type StudioSession } from '@/host/webSession'
import { useT } from '@/i18n'
import { toError } from '@/lib/errors'

type GateState = { kind: 'checking' } | { kind: 'signedIn' } | { kind: 'signedOut'; loginUrl: string; sessionEnded: boolean } | { kind: 'unreachable'; reason: string }

function stateOf(session: StudioSession): GateState {
  return session.signedIn ? { kind: 'signedIn' } : { kind: 'signedOut', loginUrl: session.loginUrl, sessionEnded: false }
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
    <section aria-labelledby="studio-about" className="flex w-full flex-col gap-5">
      <h2 id="studio-about" className="m-0 text-[12px] font-semibold tracking-[0.06em] text-muted uppercase">
        {t.signInAbout}
      </h2>
      <ul className="m-0 flex list-none flex-col gap-5 p-0">
        {t.signInPoints.map((point) => (
          <li key={point.title} className="flex gap-3">
            <CheckMark />
            <div>
              <p className="m-0 text-[15px] font-semibold text-ink">{point.title}</p>
              <p className="m-0 mt-1 leading-normal text-body">{point.body}</p>
            </div>
          </li>
        ))}
      </ul>
    </section>
  )
}

/**
 * The whole-page frame of the sign-in screens. From `lg` up it is two columns: the sign-in card on
 * one side and a brand panel on the other (`aside`, only when `about` is set). On a phone it is one
 * column: logo, card, then the points.
 */
function SignInFrame({ children, about = false }: { children: ReactNode; about?: boolean }) {
  return (
    <div className="relative box-border flex min-h-screen w-full flex-col bg-canvas text-[14px] text-ink lg:flex-row">
      <LanguageToggle className="absolute top-4 right-4 z-10 sm:top-6 sm:right-6" />
      <div className="box-border flex flex-1 flex-col items-center justify-center gap-8 px-4 py-16 sm:px-6 lg:px-12">
        <LogoLockup markSize={32} className={about ? 'self-center lg:self-start' : 'self-center'} />
        <main className="box-border flex w-full max-w-[420px] flex-col items-start gap-4 rounded-2xl border border-line bg-surface px-6 py-8 shadow-sm">
          {children}
        </main>
      </div>
      {about && (
        <aside className="box-border flex flex-1 flex-col justify-center border-t border-line bg-subtle px-4 py-12 sm:px-6 lg:border-t-0 lg:border-l lg:px-16">
          <div className="mx-auto w-full max-w-[460px]">
            <StudioPoints />
          </div>
        </aside>
      )}
    </div>
  )
}

/** "Sign in with Google": goes to the server's sign-in, which comes back to the page signed in. */
export function StudioSignInPage({ loginUrl, sessionEnded }: { loginUrl: string; sessionEnded: boolean }) {
  const t = useT().studio
  return (
    <SignInFrame about>
      <h1 className="m-0 text-[22px] font-semibold">{t.signInTitle}</h1>
      <p className="m-0 leading-normal text-ink-2">{t.signInBody}</p>
      {sessionEnded && (
        <p role="status" className="m-0 text-[13px] text-amber-strong">
          {t.sessionEnded}
        </p>
      )}
      <a href={loginUrl} className={buttonClassNames('primary', 'md', 'w-full no-underline')}>
        {t.signInWithGoogle}
      </a>
      <p className="m-0 text-[13px] text-muted">{t.signInHint}</p>
    </SignInFrame>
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
