import { getAppSettings, updateAppSettings } from '@/api/appSettings'
import { getHost } from '@/host'
import { getLocale, parseLocale, setLocale } from './locale'
import type { Locale } from './types'

/**
 * Where Graphrt Studio keeps the UI language: this browser. The team server's app settings are
 * shared by the whole team, and the language is each person's own.
 */
export const STUDIO_LOCALE_STORAGE_KEY = 'graphrt.studio.locale'

function keepsLocaleInBrowser(): boolean {
  return getHost().kind === 'web'
}

function readBrowserLocale(): Locale | null {
  try {
    return parseLocale(window.localStorage.getItem(STUDIO_LOCALE_STORAGE_KEY))
  } catch {
    // Storage can be blocked (private windows, site data turned off): the system language stays.
    return null
  }
}

function storeBrowserLocale(locale: Locale): void {
  try {
    window.localStorage.setItem(STUDIO_LOCALE_STORAGE_KEY, locale)
  } catch (error) {
    console.warn('Could not store the UI language in this browser', error)
  }
}

/**
 * Brings the UI language in line with the app settings at start-up: a stored choice wins; on
 * first launch the language picked from the system is stored, so the tray menu and the
 * notifications (written by the Rust side) use it too. A backend error keeps the current
 * language and is logged, since the window works without it. Studio reads this browser's choice.
 */
export async function syncLocaleWithSettings(): Promise<void> {
  if (keepsLocaleInBrowser()) {
    const storedLocale = readBrowserLocale()
    if (storedLocale) setLocale(storedLocale)
    return
  }
  try {
    const settings = await getAppSettings()
    const storedLocale = parseLocale(settings.language)
    if (storedLocale) {
      setLocale(storedLocale)
      return
    }
    await updateAppSettings({ ...settings, language: getLocale() })
  } catch (error) {
    console.warn('Could not read or store the UI language', error)
  }
}

/**
 * Switches the UI language and stores it in the app settings (in Studio: in this browser).
 *
 * @param locale - The chosen language (Locale)
 * @throws BackendError - when the settings cannot be read or written (the UI still switches)
 */
export async function saveLocale(locale: Locale): Promise<void> {
  setLocale(locale)
  if (keepsLocaleInBrowser()) {
    storeBrowserLocale(locale)
    return
  }
  const settings = await getAppSettings()
  await updateAppSettings({ ...settings, language: locale })
}
