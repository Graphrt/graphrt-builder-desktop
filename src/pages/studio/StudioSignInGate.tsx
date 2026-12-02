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

/** The whole-page frame of the sign-in screens: logo, language switch, one centered card. */
function SignInFrame({ children }: { children: ReactNode }) {
  return (
    <div className="relative box-border flex min-h-screen w-full flex-col items-center justify-center gap-8 bg-canvas px-4 py-12 text-[14px] text-ink sm:px-6">
      <LanguageToggle className="absolute top-4 right-4 sm:top-6 sm:right-6" />
      <LogoLockup markSize={32} />
      <main className="box-border flex w-full max-w-[420px] flex-col items-center gap-4 rounded-2xl border border-line bg-surface px-6 py-8 text-center shadow-sm">
        {children}
      </main>
    </div>
  )
}

/** "Sign in with Google": goes to the server's sign-in, which comes back to the page signed in. */
export function StudioSignInPage({ loginUrl, sessionEnded }: { loginUrl: string; sessionEnded: boolean }) {
  const t = useT().studio
  return (
    <SignInFrame>
      <h1 className="m-0 text-[20px] font-semibold">{t.signInTitle}</h1>
      <p className="m-0 leading-normal text-ink-2">{t.signInBody}</p>
      {sessionEnded && (
        <p role="status" className="m-0 text-[13px] text-amber-strong">
          {t.sessionEnded}
        </p>
      )}
      <a href={loginUrl} className={buttonClassNames('primary', 'md', 'no-underline')}>
        {t.signInWithGoogle}
      </a>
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
