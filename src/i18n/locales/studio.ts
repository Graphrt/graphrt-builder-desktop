import { defineMessages } from '../types'

/** Strings of the Graphrt Studio sign-in (src/pages/studio/StudioSignInGate.tsx). */
export const studio = defineMessages(
  {
    checkingSignIn: 'Opening Graphrt Studio…',
    signInTitle: 'Sign in to Graphrt Studio',
    signInBody: 'Build and test agents together with your team. Use the Google account of your work.',
    signInWithGoogle: 'Sign in with Google',
    sessionEnded: 'You were signed out. Sign in again to keep working.',
    couldNotReachServer: (reason: string) => `Could not reach the Studio server: ${reason}`,
    tryAgain: 'Try again',
    // en:end
  },
  {
    checkingSignIn: 'Membuka Graphrt Studio…',
    signInTitle: 'Masuk ke Graphrt Studio',
    signInBody: 'Bikin dan tes agent bareng tim kamu. Pakai akun Google kantor kamu.',
    signInWithGoogle: 'Masuk dengan Google',
    sessionEnded: 'Kamu sudah keluar. Masuk lagi untuk lanjut kerja.',
    couldNotReachServer: (reason) => `Server Studio tidak bisa dihubungi. ${reason}`,
    tryAgain: 'Coba lagi',
    // id:end
  },
)
