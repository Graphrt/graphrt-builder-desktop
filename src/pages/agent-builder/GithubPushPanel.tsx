import { useCallback, useEffect, useId, useState } from 'react'
import { Button, Spinner } from '@/components/ui'
import type {
  PushFailure,
  PushMode,
  PushOutcome,
  PushPreview,
  PushRepository,
  PushRequest,
  PushStatus,
} from '@/api/projectTypes'
import { githubPushRepositories, githubPushStatus, previewGithubPush, runGithubPush } from '@/api/projects'
import { hostCan } from '@/host'
import { useT } from '@/i18n'
import { describeError } from '@/lib/agentDisplay'

const fieldClassNames =
  'box-border h-10 w-full min-w-0 rounded-[9px] border border-line-heavy bg-surface px-3 text-[14px] text-ink outline-none focus:border-brand focus:ring-2 focus:ring-brand-line disabled:opacity-60'

type Step = 'loading' | 'blocked' | 'choose' | 'checking' | 'review' | 'pushing' | 'done'
type Place = 'new' | 'existing'

/** A repository name from an agent's name: lowercase letters, digits and dashes. */
export function repositoryNameFor(agentName: string): string {
  const slug = agentName
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '')
  return slug || 'graphrt-agent'
}

type Ready = Extract<PushPreview, { status: 'ready' }>

/**
 * "Push to GitHub" next to Export on the Source tab: a short wizard that puts the project (the
 * same files Export writes) in a new repository or an existing one. The sign-in is the host's
 * (the computer's GitHub sign-in on the desktop, the team's GitHub connection in Studio), so
 * nobody types a password or a token. A repository with content gets a pull request unless the
 * person looks at the changes and confirms a push to its default branch. The last destination
 * is remembered, so the next push opens on its review.
 */
export function GithubPushPanel({ agentId, agentName, onClose }: { agentId: string; agentName: string; onClose: () => void }) {
  const t = useT().githubPush
  const warning = useT().builder.sourceFiles.exportWarning
  const nameId = useId()
  const [step, setStep] = useState<Step>('loading')
  const [status, setStatus] = useState<PushStatus | null>(null)
  const [place, setPlace] = useState<Place>('new')
  const [owner, setOwner] = useState('')
  const [name, setName] = useState(repositoryNameFor(agentName))
  const [keepPrivate, setKeepPrivate] = useState(true)
  const [repositories, setRepositories] = useState<PushRepository[]>([])
  const [picked, setPicked] = useState('')
  const [typed, setTyped] = useState('')
  const [folder, setFolder] = useState('')
  const [preview, setPreview] = useState<Ready | null>(null)
  const [how, setHow] = useState<PushMode>('pull_request')
  const [confirmed, setConfirmed] = useState(false)
  const [outcome, setOutcome] = useState<Extract<PushOutcome, { status: 'pushed' | 'nothing_to_push' }> | null>(null)
  const [failure, setFailure] = useState<{ reason: PushFailure; detail: string | null } | null>(null)

  const existingRepository = (typed.trim() || picked).trim()

  const requestFor = useCallback(
    (mode: PushMode, base: string | null, destination?: { repository: string; folder: string }): PushRequest => ({
      destination: destination
        ? { kind: 'existing', repository: destination.repository }
        : place === 'new'
          ? { kind: 'new', owner: owner || null, name: name.trim(), private: keepPrivate }
          : { kind: 'existing', repository: existingRepository },
      folder: destination ? destination.folder : folder.trim(),
      mode,
      confirmedBase: base,
    }),
    [place, owner, name, keepPrivate, existingRepository, folder],
  )

  const check = useCallback(
    async (request: PushRequest) => {
      setStep('checking')
      setFailure(null)
      try {
        const result = await previewGithubPush(agentId, request)
        if (result.status === 'failed') {
          setFailure({ reason: result.reason, detail: result.detail })
          setStep('choose')
          return
        }
        setPreview(result)
        setHow('pull_request')
        setConfirmed(false)
        setStep('review')
      } catch (error) {
        setFailure({ reason: 'other', detail: describeError(error) })
        setStep('choose')
      }
    },
    [agentId],
  )

  const load = useCallback(async () => {
    setStep('loading')
    setFailure(null)
    try {
      const loaded = await githubPushStatus(agentId)
      setStatus(loaded)
      if (!loaded.available) {
        setStep('blocked')
        return
      }
      const firstOwner = loaded.owners.find((candidate) => candidate.canCreate)
      setOwner(firstOwner?.login ?? '')
      if (!firstOwner) setPlace('existing')
      githubPushRepositories()
        .then((listed) => setRepositories(listed.repositories))
        .catch(() => setRepositories([]))
      if (loaded.remembered) {
        // The next push goes to the same place: straight to what would change there.
        setPlace('existing')
        setTyped(loaded.remembered.repository)
        setFolder(loaded.remembered.folder ?? '')
        await check(requestFor('pull_request', null, { repository: loaded.remembered.repository, folder: loaded.remembered.folder ?? '' }))
        return
      }
      setStep('choose')
    } catch (error) {
      setFailure({ reason: 'other', detail: describeError(error) })
      setStep('blocked')
    }
    // `requestFor` changes with the form; the status is read once per opening.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [agentId, check])

  useEffect(() => {
    void load()
  }, [load])

  async function push() {
    if (!preview) return
    const mode: PushMode = preview.fresh ? 'default_branch' : how
    const destination = place === 'new' ? undefined : { repository: preview.repository, folder: preview.folder ?? '' }
    setStep('pushing')
    setFailure(null)
    try {
      const result = await runGithubPush(agentId, requestFor(mode, preview.base, destination))
      if (result.status === 'failed') {
        setFailure({ reason: result.reason, detail: result.detail })
        if (result.reason === 'changed' || result.reason === 'needs_confirmation') {
          await check(requestFor('pull_request', null, { repository: preview.repository, folder: preview.folder ?? '' }))
          setFailure({ reason: result.reason, detail: result.detail })
        } else {
          setStep('review')
        }
        return
      }
      setOutcome(result)
      setStep('done')
    } catch (error) {
      setFailure({ reason: 'other', detail: describeError(error) })
      setStep('review')
    }
  }

  const canGoOn =
    place === 'new' ? name.trim().length > 0 && owner !== '' : existingRepository.length > 0

  return (
    <section aria-label={t.title} className="flex flex-col gap-3 rounded-xl border border-line bg-subtle p-4">
      <div className="flex items-center justify-between gap-3">
        <h3 className="m-0 text-[15px] font-semibold text-ink">{t.title}</h3>
        <Button variant="ghost" size="sm" onClick={onClose}>
          {t.close}
        </Button>
      </div>
      {(step === 'loading' || step === 'checking' || step === 'pushing') && (
        <p role="status" className="m-0 flex items-center gap-2 text-[13px] text-ink-2">
          <Spinner className="size-3.5" />
          {step === 'pushing' ? t.pushing : t.loading}
        </p>
      )}
      {step === 'blocked' && status && <Blocked status={status} problem={failure} onRetry={() => void load()} />}
      {step === 'choose' && (
        <div className="flex flex-col gap-3">
          {status?.account && <p className="m-0 text-[12px] text-muted">{t.signedInAs(status.account)}</p>}
          <fieldset className="m-0 flex flex-col gap-2 border-0 p-0">
            <legend className="mb-1 text-[13px] font-semibold text-ink">{t.whereTitle}</legend>
            {status && status.owners.some((candidate) => candidate.canCreate) && (
              <label className="flex items-center gap-2 text-[13px] text-body">
                <input type="radio" name={nameId} checked={place === 'new'} onChange={() => setPlace('new')} />
                {t.newRepository}
              </label>
            )}
            <label className="flex items-center gap-2 text-[13px] text-body">
              <input type="radio" name={nameId} checked={place === 'existing'} onChange={() => setPlace('existing')} />
              {t.existingRepository}
            </label>
          </fieldset>
          {place === 'new' ? (
            <div className="flex flex-col gap-2">
              {status && status.owners.length > 1 && (
                <label className="flex flex-col gap-1 text-[13px] text-ink-2">
                  {t.owner}
                  <select className={fieldClassNames} value={owner} onChange={(event) => setOwner(event.target.value)}>
                    {status.owners
                      .filter((candidate) => candidate.canCreate)
                      .map((candidate) => (
                        <option key={candidate.login} value={candidate.login}>
                          {candidate.login}
                        </option>
                      ))}
                  </select>
                </label>
              )}
              <label className="flex flex-col gap-1 text-[13px] text-ink-2">
                {t.repositoryName}
                <input className={fieldClassNames} value={name} onChange={(event) => setName(event.target.value)} spellCheck={false} />
              </label>
              <label className="flex items-center gap-2 text-[13px] text-body">
                <input type="checkbox" checked={keepPrivate} onChange={(event) => setKeepPrivate(event.target.checked)} />
                {t.keepPrivate}
              </label>
            </div>
          ) : (
            <div className="flex flex-col gap-2">
              {repositories.length > 0 && (
                <label className="flex flex-col gap-1 text-[13px] text-ink-2">
                  {t.pickRepository}
                  <select
                    className={fieldClassNames}
                    value={picked}
                    onChange={(event) => {
                      setPicked(event.target.value)
                      setTyped('')
                    }}
                  >
                    <option value="">{t.pickPlaceholder}</option>
                    {repositories.map((repository) => (
                      <option key={repository.fullName} value={repository.fullName}>
                        {repository.fullName}
                      </option>
                    ))}
                  </select>
                </label>
              )}
              <label className="flex flex-col gap-1 text-[13px] text-ink-2">
                {t.orTypeRepository}
                <input className={fieldClassNames} value={typed} onChange={(event) => setTyped(event.target.value)} spellCheck={false} placeholder="acme/reports" />
              </label>
              <label className="flex flex-col gap-1 text-[13px] text-ink-2">
                {t.folder}
                <input className={fieldClassNames} value={folder} onChange={(event) => setFolder(event.target.value)} spellCheck={false} />
                <span className="text-[12px] text-muted">{t.folderHint}</span>
              </label>
            </div>
          )}
          <div className="flex flex-wrap items-center gap-3">
            <Button size="sm" disabled={!canGoOn} onClick={() => void check(requestFor('pull_request', null))}>
              {t.next}
            </Button>
          </div>
        </div>
      )}
      {step === 'review' && preview && (
        <Review
          preview={preview}
          place={place}
          how={how}
          confirmed={confirmed}
          onHow={(next) => {
            setHow(next)
            setConfirmed(false)
          }}
          onConfirm={setConfirmed}
          onPush={() => void push()}
          onBack={() => setStep('choose')}
        />
      )}
      {step === 'done' && outcome && <Done outcome={outcome} />}
      {failure && step !== 'blocked' && <FailureLine failure={failure} />}
      <p className="m-0 text-[12px] text-muted">{warning}</p>
    </section>
  )
}

function FailureLine({ failure }: { failure: { reason: PushFailure; detail: string | null } }) {
  const t = useT().githubPush
  return (
    <div role="alert" className="flex flex-col gap-0.5 text-[13px] text-danger">
      <span>{t.failure[failure.reason]}</span>
      {failure.detail && <span className="text-[12px] text-muted">{t.detail(failure.detail)}</span>}
    </div>
  )
}

/** There is no connection to push with: what to do about it, in words. */
function Blocked({
  status,
  problem,
  onRetry,
}: {
  status: PushStatus
  problem: { reason: PushFailure; detail: string | null } | null
  onRetry: () => void
}) {
  const t = useT().githubPush
  const reason = status.problem
  let explanation: string
  if (reason === 'tools_missing') explanation = t.toolsMissing
  else if (reason === 'sign_in_needed' && hostCan('fileUploads')) explanation = status.canConnect ? t.studioConnectOwner : t.studioConnectOthers
  else if (reason === 'sign_in_needed') explanation = t.signInNeeded
  else if (reason === 'no_write_access') explanation = t.studioNeedsWrite
  else explanation = reason ? t.failure[reason] : t.signInNeeded
  return (
    <div className="flex flex-col gap-3">
      <p className="m-0 text-[13px] font-semibold text-ink">{t.notConnectedTitle}</p>
      <p className="m-0 text-[13px] text-body">{explanation}</p>
      {problem?.detail && <p className="m-0 text-[12px] text-muted">{t.detail(problem.detail)}</p>}
      <div className="flex flex-wrap gap-2">
        {status.canConnect && status.connectUrl && (
          <Button size="sm" onClick={() => window.location.assign(status.connectUrl ?? '/')}>
            {t.connect}
          </Button>
        )}
        <Button variant="secondary" size="sm" onClick={onRetry}>
          {t.tryAgain}
        </Button>
      </div>
    </div>
  )
}

function Review({
  preview,
  place,
  how,
  confirmed,
  onHow,
  onConfirm,
  onPush,
  onBack,
}: {
  preview: Ready
  place: Place
  how: PushMode
  confirmed: boolean
  onHow: (mode: PushMode) => void
  onConfirm: (value: boolean) => void
  onPush: () => void
  onBack: () => void
}) {
  const t = useT().githubPush
  const howId = useId()
  const branch = preview.defaultBranch ?? 'main'
  const nothing = !preview.fresh && preview.changes.length === 0
  const direct = !preview.fresh && how === 'default_branch'
  const fileCount = preview.changes.length
  return (
    <div className="flex flex-col gap-3">
      <p className="m-0 text-[14px] font-semibold text-ink">{t.reviewTitle(preview.repository)}</p>
      {place === 'new' ? (
        <p className="m-0 text-[13px] text-body">{t.reviewNew(fileCount, preview.private ? t.private : t.public)}</p>
      ) : preview.fresh ? (
        <p className="m-0 text-[13px] text-body">{t.reviewFresh(fileCount)}</p>
      ) : null}
      {preview.folder && <p className="m-0 font-mono text-[12px] text-muted">{preview.folder}/</p>}
      {!preview.fresh && !nothing && (
        <div className="flex flex-col gap-1">
          <span className="text-[13px] font-semibold text-ink">{t.changesTitle}</span>
          <ul className="m-0 flex max-h-48 list-none flex-col gap-0.5 overflow-auto p-0">
            {preview.changes.map((item) => (
              <li key={item.path} className="flex items-center gap-2 font-mono text-[12px] text-ink-2">
                <span className="w-16 shrink-0 text-muted">{t.change[item.change]}</span>
                {item.path}
              </li>
            ))}
          </ul>
          {preview.unchanged > 0 && <span className="text-[12px] text-muted">{t.unchanged(preview.unchanged)}</span>}
        </div>
      )}
      {preview.othersKept > 0 && <p className="m-0 text-[12px] text-muted">{t.othersKept(preview.othersKept)}</p>}
      {nothing && <p className="m-0 text-[13px] text-body">{t.nothingChanges}</p>}
      {!preview.fresh && !nothing && (
        <fieldset className="m-0 flex flex-col gap-2 border-0 p-0">
          <legend className="mb-1 text-[13px] font-semibold text-ink">{t.howTitle}</legend>
          <label className="flex items-start gap-2 text-[13px] text-body">
            <input type="radio" name={howId} checked={how === 'pull_request'} onChange={() => onHow('pull_request')} className="mt-0.5" />
            {t.howPullRequest}
          </label>
          <label className="flex items-start gap-2 text-[13px] text-body">
            <input type="radio" name={howId} checked={how === 'default_branch'} onChange={() => onHow('default_branch')} className="mt-0.5" />
            {t.howDefault(branch)}
          </label>
          {direct && (
            <label className="flex items-start gap-2 rounded-lg border border-danger-line bg-danger-tint p-2 text-[13px] text-ink">
              <input type="checkbox" checked={confirmed} onChange={(event) => onConfirm(event.target.checked)} className="mt-0.5" />
              {t.confirmDefault(branch)}
            </label>
          )}
        </fieldset>
      )}
      <div className="flex flex-wrap gap-2">
        {!nothing && (
          <Button size="sm" disabled={direct && !confirmed} onClick={onPush}>
            {preview.fresh || direct ? t.push : t.pullRequestButton}
          </Button>
        )}
        <Button variant="secondary" size="sm" onClick={onBack}>
          {nothing ? t.back : t.useAnother}
        </Button>
      </div>
    </div>
  )
}

function Done({ outcome }: { outcome: Extract<PushOutcome, { status: 'pushed' | 'nothing_to_push' }> }) {
  const t = useT().githubPush
  const repositoryUrl = `https://github.com/${outcome.repository}`
  let line: string
  if (outcome.status === 'nothing_to_push') line = t.doneNothing(outcome.repository)
  else if (outcome.createdRepository) line = t.doneNew(outcome.repository)
  else line = outcome.pullRequestUrl ? t.donePullRequest(outcome.repository) : t.doneCommit(outcome.repository)
  return (
    <div className="flex flex-col gap-2">
      <p role="status" className="m-0 text-[13px] font-semibold text-ink">
        {line}
      </p>
      <div className="flex flex-wrap gap-3 text-[13px]">
        {outcome.status === 'pushed' && outcome.pullRequestUrl && (
          <a href={outcome.pullRequestUrl} target="_blank" rel="noreferrer noopener">
            {t.openPullRequest}
          </a>
        )}
        <a href={repositoryUrl} target="_blank" rel="noreferrer noopener">
          {t.openRepository}
        </a>
      </div>
      {!(outcome.status === 'pushed' && outcome.pullRequestUrl) && (
        <p className="m-0 text-[12px] text-muted">
          {t.importAddress} <code className="font-mono">{outcome.importAddress}</code>
        </p>
      )}
      <p className="m-0 text-[12px] text-muted">{t.nextTime}</p>
    </div>
  )
}
