import { useId, useState, type FormEvent } from 'react'
import type { BeginRecordingRequest } from '@/api/browserRecorderTypes'
import { Button, Icon, Spinner } from '@/components/ui'
import { useT } from '@/i18n'
import { Notice } from './Notice'
import { hintClassNames, inputClassNames, labelClassNames, problemClassNames } from './fieldStyles'
import { isProfileName, parseSites, siteOfAddress, sitesProblem } from './sites'

type LoginMode = 'none' | 'saved' | 'new'

/**
 * Step 1: what to record. The name, the page to start on, the sites the recording may act on
 * (filled from the page's own site, the person confirms or changes them) and whether to log in.
 */
export function SetupStep({ busy, failure, onStart }: { busy: boolean; failure: string | null; onStart: (request: BeginRecordingRequest) => void }) {
  const t = useT().browserRecorder
  const ids = { name: useId(), url: useId(), sites: useId(), profile: useId() }
  const [name, setName] = useState('')
  const [url, setUrl] = useState('')
  // `null` while the person has not edited the list: it follows the page's site.
  const [sitesText, setSitesText] = useState<string | null>(null)
  const [loginMode, setLoginMode] = useState<LoginMode>('none')
  const [profile, setProfile] = useState('')
  const [touched, setTouched] = useState(false)

  const startSite = siteOfAddress(url)
  const shownSites = sitesText ?? startSite ?? ''
  const sites = parseSites(shownSites)
  const urlBad = url.trim() !== '' && startSite === null
  const sitesBad = sitesProblem(url, sites) !== null
  const profileBad = loginMode !== 'none' && !isProfileName(profile.trim())
  const ready = name.trim() !== '' && startSite !== null && !sitesBad && !profileBad && sites.length > 0

  function submit(event: FormEvent) {
    event.preventDefault()
    setTouched(true)
    if (!ready || busy) return
    onStart({ name: name.trim(), url: url.trim(), domains: sites, profile: loginMode === 'none' ? null : profile.trim(), logInFirst: loginMode === 'new' })
  }

  return (
    <form onSubmit={submit} className="flex flex-col gap-5">
      <Notice tone="warn">{t.notice}</Notice>
      <label htmlFor={ids.name} className={labelClassNames}>
        {t.nameLabel}
        <input id={ids.name} className={inputClassNames} value={name} maxLength={60} placeholder={t.namePlaceholder} onChange={(event) => setName(event.target.value)} disabled={busy} />
      </label>
      <label htmlFor={ids.url} className={labelClassNames}>
        {t.urlLabel}
        <input id={ids.url} type="url" inputMode="url" className={inputClassNames} value={url} placeholder={t.urlPlaceholder} onChange={(event) => setUrl(event.target.value)} disabled={busy} aria-invalid={urlBad} />
        {(urlBad || (touched && startSite === null)) && <span className={problemClassNames}>{t.urlProblem}</span>}
      </label>
      <label htmlFor={ids.sites} className={labelClassNames}>
        {t.sitesLabel}
        <textarea
          id={ids.sites}
          rows={Math.min(4, Math.max(2, sites.length))}
          className={`${inputClassNames} h-auto py-2 font-mono`}
          value={shownSites}
          onChange={(event) => setSitesText(event.target.value)}
          disabled={busy}
          aria-invalid={sitesBad}
        />
        <span className={hintClassNames}>{t.sitesHint}</span>
        {sitesBad && <span className={problemClassNames}>{t.sitesProblem}</span>}
      </label>
      <fieldset className="m-0 flex min-w-0 flex-col gap-2 border-0 p-0" disabled={busy}>
        <legend className="mb-1 p-0 text-[13px] font-semibold text-ink">{t.loginTitle}</legend>
        {(
          [
            ['none', t.loginNone],
            ['saved', t.loginSaved],
            ['new', t.loginNew],
          ] as const
        ).map(([mode, label]) => (
          <label key={mode} className="flex cursor-pointer items-center gap-2 text-[14px] text-ink">
            <input type="radio" name="login-mode" checked={loginMode === mode} onChange={() => setLoginMode(mode)} />
            {label}
          </label>
        ))}
        {loginMode !== 'none' && (
          <label htmlFor={ids.profile} className={`${labelClassNames} mt-1`}>
            {t.profileLabel}
            <input id={ids.profile} className={inputClassNames} value={profile} maxLength={40} placeholder="dashboard-tugas" onChange={(event) => setProfile(event.target.value)} aria-invalid={profileBad && profile !== ''} />
            <span className={hintClassNames}>{t.profileHint}</span>
            {profileBad && profile !== '' && <span className={problemClassNames}>{t.profileProblem}</span>}
          </label>
        )}
      </fieldset>
      {failure && <Notice tone="error">{failure}</Notice>}
      <div>
        <Button type="submit" disabled={busy || (touched && !ready)}>
          {busy ? <Spinner /> : <Icon name="monitor" size={16} />}
          {busy ? t.starting : t.start}
        </Button>
      </div>
    </form>
  )
}
