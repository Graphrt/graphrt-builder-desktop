import { useId, useRef, useState, type DragEvent, type FormEvent } from 'react'
import { Button, Icon, Spinner, joinClassNames, type IconName } from '@/components/ui'
import type { GithubAppStatus } from '@/api/projectTypes'
import { useT } from '@/i18n'
import { ImportNotice } from './ImportNotice'
import { PrivateRepoPanel } from './PrivateRepoPanel'
import { githubFieldProblem, parseGithubRepository } from './githubSource'

/** Where the project comes from: a folder (desktop app), an uploaded zip (Studio), or a GitHub repository. */
export type SourceKind = 'folder' | 'zip' | 'github'

/** The three fields of "From GitHub", kept by the page so Back finds them filled. */
export interface GithubFields {
  repository: string
  branch: string
  subfolder: string
}

export const emptyGithubFields: GithubFields = { repository: '', branch: '', subfolder: '' }

/** "From GitHub": a public repository by its address, or a private one the team connected. */
export type GithubVisibility = 'public' | 'private'

/** What step 1 is doing: uploading a zip, copying from GitHub, or reading the project. */
export type SourceBusy = 'uploading' | 'cloning' | 'reading' | null

/** A problem shown in the step's card. */
export interface StepFailure {
  title: string
  hint?: string
  detail?: string | null
}

const inputClassNames =
  'box-border h-11 w-full min-w-0 rounded-[9px] border border-line-heavy bg-surface px-3 text-[14px] text-ink outline-none placeholder:text-muted focus:border-brand focus:ring-2 focus:ring-brand-line disabled:opacity-60'
const labelClassNames = 'flex min-w-0 flex-col gap-1.5 text-[13px] font-semibold text-ink'
const fieldClassNames = 'flex min-w-0 flex-col gap-1.5'

/** From this computer / From GitHub in the desktop app, Upload zip / From GitHub in Studio. */
function SourceTabs({ kind, studio, onChange, disabled }: { kind: SourceKind; studio: boolean; onChange: (kind: SourceKind) => void; disabled: boolean }) {
  const t = useT().projects
  const tabs: Array<{ key: SourceKind; label: string; icon: IconName }> = [
    studio ? { key: 'zip', label: t.sourceZip, icon: 'upload' } : { key: 'folder', label: t.sourceFolder, icon: 'monitor' },
    { key: 'github', label: t.sourceGithub, icon: 'link' },
  ]
  return (
    <div role="tablist" aria-label={t.sourceTabsLabel} className="flex w-full gap-1 rounded-[10px] bg-selected p-1 sm:w-fit">
      {tabs.map((tab) => {
        const isActive = tab.key === kind
        return (
          <button
            key={tab.key}
            type="button"
            role="tab"
            id={`import-source-tab-${tab.key}`}
            aria-selected={isActive}
            aria-controls={`import-source-panel-${tab.key}`}
            disabled={disabled}
            onClick={() => onChange(tab.key)}
            className={joinClassNames(
              'flex h-9 flex-1 cursor-pointer items-center justify-center gap-2 rounded-[7px] border-0 px-4 text-[13px] whitespace-nowrap disabled:cursor-default sm:flex-none',
              isActive ? 'bg-surface font-semibold text-ink shadow-sm' : 'bg-transparent font-medium text-body hover:text-ink',
            )}
          >
            <Icon name={tab.icon} size={16} className={isActive ? 'text-brand' : undefined} />
            {tab.label}
          </button>
        )
      })}
    </div>
  )
}

/** A spinner with what is happening, for the copy and the read. */
function BusyLine({ title, hint }: { title: string; hint?: string }) {
  return (
    <div role="status" className="flex items-center gap-3 rounded-xl border border-brand-line bg-brand-tint p-3.5">
      <Spinner />
      <span className="flex min-w-0 flex-col">
        <span className="font-medium text-ink">{title}</span>
        {hint && <span className="text-[13px] text-body">{hint}</span>}
      </span>
    </div>
  )
}

function FolderPanel({ busy, disabled, onChooseFolder }: { busy: SourceBusy; disabled: boolean; onChooseFolder: () => void }) {
  const t = useT().projects
  return (
    <div className="flex min-h-[200px] flex-col items-center justify-center gap-4 rounded-xl border-2 border-dashed border-line-heavy bg-subtle p-6 text-center">
      <span aria-hidden="true" className="flex size-12 shrink-0 items-center justify-center rounded-full bg-brand-soft text-brand">
        <Icon name="upload" size={22} />
      </span>
      <span className="flex min-w-0 flex-col gap-1">
        <span className="text-[16px] font-semibold text-ink">{t.chooseFolderTitle}</span>
        <span className="text-[13px] text-body">{t.chooseFolderHint}</span>
      </span>
      <Button onClick={onChooseFolder} disabled={disabled || busy !== null}>
        {t.chooseFolder}
      </Button>
    </div>
  )
}

/** Studio: the zip of the project, picked or dropped in the page. While it is sent the same area shows the progress. */
function ZipPanel({ busy, uploadingName, disabled, onChooseZip }: { busy: SourceBusy; uploadingName: string | null; disabled: boolean; onChooseZip: (file: File) => void }) {
  const t = useT().projects
  const input = useRef<HTMLInputElement>(null)
  const [dragging, setDragging] = useState(false)
  const locked = disabled || busy !== null

  function choose(files: FileList | null) {
    const file = files?.[0]
    if (file) onChooseZip(file)
  }

  function drop(event: DragEvent) {
    event.preventDefault()
    setDragging(false)
    if (!locked) choose(event.dataTransfer.files)
  }

  return (
    <div
      onDragOver={(event) => {
        event.preventDefault()
        if (!locked) setDragging(true)
      }}
      onDragLeave={() => setDragging(false)}
      onDrop={drop}
      className={joinClassNames(
        'flex min-h-[220px] flex-col items-center justify-center gap-4 rounded-xl border-2 border-dashed p-6 text-center transition-colors motion-reduce:transition-none',
        dragging ? 'border-brand bg-brand-tint' : 'border-line-heavy bg-subtle',
      )}
    >
      {busy === 'uploading' && uploadingName ? (
        <div role="status" className="flex flex-col items-center gap-3">
          <Spinner className="size-7" />
          <span className="flex min-w-0 flex-col gap-1">
            <span className="text-[16px] font-semibold break-all text-ink">{t.zipUploading(uploadingName)}</span>
            <span className="text-[13px] text-body">{t.zipUploadingHint}</span>
          </span>
        </div>
      ) : (
        <>
          <span aria-hidden="true" className={'flex size-12 shrink-0 items-center justify-center rounded-full bg-brand-soft text-brand'}>
            <Icon name="upload" size={22} />
          </span>
          <span className="flex min-w-0 flex-col gap-1">
            <span className="text-[16px] font-semibold text-ink">{t.zipTitle}</span>
            <span className="text-[13px] text-body">{t.zipHint}</span>
          </span>
          <Button onClick={() => input.current?.click()} disabled={locked}>
            {t.zipChoose}
          </Button>
        </>
      )}
      <input
        ref={input}
        type="file"
        accept=".zip,application/zip,application/x-zip-compressed"
        aria-label={t.zipInputLabel}
        className="sr-only"
        tabIndex={-1}
        disabled={locked}
        onChange={(event) => {
          choose(event.target.files)
          // The same file can be chosen again after a failure.
          event.target.value = ''
        }}
      />
    </div>
  )
}

/** The branch and folder a `/tree/<branch>/<folder>` link names ('' for none). */
function linkOptionsOf(repository: string): { branch: string; subfolder: string } {
  const parsed = parseGithubRepository(repository)
  return { branch: parsed?.branch ?? '', subfolder: parsed?.subfolder ?? '' }
}

function GithubPanel({
  fields,
  onFieldsChange,
  busy,
  disabled,
  studio,
  appStatus,
  visibility,
  onVisibilityChange,
  onAppStatusChange,
  onSubmit,
  onUseZip,
}: {
  fields: GithubFields
  onFieldsChange: (fields: GithubFields) => void
  busy: SourceBusy
  disabled: boolean
  studio: boolean
  /** Studio: whether private repositories can be connected (null: not known yet, or not offered). */
  appStatus: GithubAppStatus | null
  visibility: GithubVisibility
  onVisibilityChange: (visibility: GithubVisibility) => void
  onAppStatusChange: () => void
  onSubmit: (privateRepository: boolean) => void
  /** Studio: a private repository goes through "Upload zip". */
  onUseZip: () => void
}) {
  const t = useT().projects
  const ids = useId()
  const repositoryInput = useRef<HTMLInputElement>(null)
  /** The branch and folder the address's link gave last, so a typed option is never overwritten. */
  const linkOptions = useRef(linkOptionsOf(fields.repository))
  const [showProblem, setShowProblem] = useState(false)
  const [optionsOpen, setOptionsOpen] = useState(fields.branch !== '' || fields.subfolder !== '')
  const privateOffered = studio && appStatus !== null
  const privateMode = privateOffered && visibility === 'private'
  const problem = githubFieldProblem(fields.repository, fields.branch, fields.subfolder)
  const visibleProblem = showProblem ? problem : null
  const locked = disabled || busy !== null

  function changeRepository(repository: string) {
    const fromLink = linkOptionsOf(repository)
    const next = { ...fields, repository }
    // A /tree/<branch>/<folder> link fills the options, and keeps them in step while the
    // address is typed or pasted, until the person edits an option themselves.
    if (fields.branch === '' || fields.branch === linkOptions.current.branch) next.branch = fromLink.branch
    if (fields.subfolder === '' || fields.subfolder === linkOptions.current.subfolder) next.subfolder = fromLink.subfolder
    linkOptions.current = fromLink
    if ((next.branch && next.branch !== fields.branch) || (next.subfolder && next.subfolder !== fields.subfolder)) setOptionsOpen(true)
    onFieldsChange(next)
  }

  function submit(event: FormEvent) {
    event.preventDefault()
    if (problem) {
      setShowProblem(true)
      if (problem === 'invalid_url') repositoryInput.current?.focus()
      else setOptionsOpen(true)
      return
    }
    onSubmit(privateMode)
  }

  const repositoryProblemId = `${ids}-repository-problem`
  const optionsProblemId = `${ids}-options-problem`
  return (
    <form noValidate onSubmit={submit} className="flex flex-col gap-4">
      {privateOffered && (
        <div role="radiogroup" aria-label={t.githubVisibilityLabel} className="grid grid-cols-1 gap-2 sm:grid-cols-2">
          {(['public', 'private'] as const).map((option) => {
            const isOn = option === visibility
            return (
              <button
                key={option}
                type="button"
                role="radio"
                aria-checked={isOn}
                disabled={locked}
                onClick={() => onVisibilityChange(option)}
                className={joinClassNames(
                  'flex cursor-pointer items-center gap-3 rounded-xl border p-3 text-left text-[14px] disabled:cursor-default',
                  isOn ? 'border-brand bg-brand-tint font-semibold text-ink ring-1 ring-brand' : 'border-line-heavy bg-surface font-medium text-body hover:border-brand-line-2',
                )}
              >
                <Icon name={option === 'public' ? 'link' : 'plug'} size={16} className={isOn ? 'text-brand' : 'text-muted'} />
                <span className="flex min-w-0 flex-col">
                  <span>{option === 'public' ? t.githubPublic : t.githubPrivate}</span>
                  <span className="text-[12px] font-normal text-body">{option === 'public' ? t.githubPublicHint : t.githubPrivateHint}</span>
                </span>
              </button>
            )
          })}
        </div>
      )}
      {privateMode && appStatus && (
        <PrivateRepoPanel
          status={appStatus}
          repository={fields.repository}
          onRepositoryChange={(repository) => onFieldsChange({ ...fields, repository })}
          onStatusChange={onAppStatusChange}
          disabled={locked}
        />
      )}
      <div className={joinClassNames(fieldClassNames, privateMode && 'hidden')}>
        <label htmlFor={`${ids}-repository`} className="text-[13px] font-semibold text-ink">
          {t.githubRepository}
        </label>
        <input
          id={`${ids}-repository`}
          ref={repositoryInput}
          type="text"
          inputMode="url"
          autoComplete="off"
          spellCheck={false}
          value={fields.repository}
          placeholder={t.githubRepositoryPlaceholder}
          disabled={locked}
          aria-invalid={visibleProblem === 'invalid_url'}
          aria-describedby={visibleProblem === 'invalid_url' ? repositoryProblemId : `${ids}-repository-hint`}
          onChange={(event) => changeRepository(event.target.value)}
          onBlur={() => setShowProblem(fields.repository.trim() !== '')}
          className={joinClassNames(inputClassNames, visibleProblem === 'invalid_url' && 'border-danger focus:border-danger')}
        />
        {visibleProblem === 'invalid_url' ? (
          <span id={repositoryProblemId} className="text-[13px] text-danger">
            {t.githubInvalid.invalid_url}
          </span>
        ) : (
          <span id={`${ids}-repository-hint`} className="text-[13px] text-body">
            {t.githubRepositoryHint}
          </span>
        )}
      </div>
      <details open={optionsOpen} onToggle={(event) => setOptionsOpen(event.currentTarget.open)} className="group">
        <summary className="flex w-fit cursor-pointer list-none items-center gap-1.5 rounded-lg py-1 pr-2 text-[13px] font-semibold text-ink-2 hover:text-ink [&::-webkit-details-marker]:hidden">
          <Icon name="chevronRight" size={16} className="text-muted transition-transform group-open:rotate-90 motion-reduce:transition-none" />
          {t.githubMoreOptions}
        </summary>
        <div className="mt-2 flex flex-col gap-3 rounded-xl border border-line bg-subtle p-4">
          <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
            <label className={labelClassNames}>
              {t.githubBranch}
              <input
                type="text"
                autoComplete="off"
                spellCheck={false}
                value={fields.branch}
                placeholder={t.githubBranchPlaceholder}
                disabled={locked}
                aria-invalid={visibleProblem === 'invalid_branch'}
                aria-describedby={visibleProblem === 'invalid_branch' ? optionsProblemId : undefined}
                onChange={(event) => onFieldsChange({ ...fields, branch: event.target.value })}
                className={joinClassNames(inputClassNames, visibleProblem === 'invalid_branch' && 'border-danger focus:border-danger')}
              />
            </label>
            <label className={labelClassNames}>
              {t.githubSubfolder}
              <input
                type="text"
                autoComplete="off"
                spellCheck={false}
                value={fields.subfolder}
                placeholder={t.githubSubfolderPlaceholder}
                disabled={locked}
                aria-invalid={visibleProblem === 'invalid_subfolder'}
                aria-describedby={visibleProblem === 'invalid_subfolder' ? optionsProblemId : undefined}
                onChange={(event) => onFieldsChange({ ...fields, subfolder: event.target.value })}
                className={joinClassNames(inputClassNames, visibleProblem === 'invalid_subfolder' && 'border-danger focus:border-danger')}
              />
            </label>
          </div>
          {(visibleProblem === 'invalid_branch' || visibleProblem === 'invalid_subfolder') && (
            <span id={optionsProblemId} className="text-[13px] text-danger">
              {t.githubInvalid[visibleProblem]}
            </span>
          )}
        </div>
      </details>
      {!privateMode && (
        <div className="flex flex-col items-start gap-2 rounded-xl border border-line bg-subtle p-3.5 text-[13px] text-body sm:flex-row sm:items-center sm:gap-3">
          <Icon name="info" size={18} className="shrink-0 text-brand" />
          <p className="m-0 min-w-0 flex-1">{studio ? (privateOffered ? t.githubPublicNoteWithApp : t.githubPublicNote) : t.githubPrivateNote}</p>
          {studio && !privateOffered && (
            <Button variant="secondary" size="sm" onClick={onUseZip} className="shrink-0">
              {t.githubUseZip}
            </Button>
          )}
        </div>
      )}
      <div className="flex justify-end border-t border-line pt-4">
        <Button type="submit" disabled={locked || fields.repository.trim() === ''}>
          {t.githubCopy}
          <Icon name="arrowRight" size={16} />
        </Button>
      </div>
    </form>
  )
}

/**
 * Step 1: where the project is. A folder on this computer (the system picker), or in Studio a
 * zip the person uploads, or a GitHub repository (copied by the app, see `cloneGithubProject`);
 * all end in the same Check step.
 */
export function SourceStep({
  kind,
  onKindChange,
  fields,
  onFieldsChange,
  busy,
  cloningRepository,
  failure,
  disabled,
  studio,
  appStatus,
  visibility,
  onVisibilityChange,
  onAppStatusChange,
  githubReturn,
  onChooseFolder,
  onChooseZip,
  onCloneGithub,
}: {
  kind: SourceKind
  onKindChange: (kind: SourceKind) => void
  fields: GithubFields
  onFieldsChange: (fields: GithubFields) => void
  busy: SourceBusy
  /** "owner/repo" while it is being copied, the zip's file name while it is uploaded. */
  cloningRepository: string | null
  failure: StepFailure | null
  /** Not the desktop app: nothing can be read. */
  disabled: boolean
  /** Graphrt Studio: a zip instead of a folder, and public repositories only. */
  studio: boolean
  /** Studio: private repositories through the GitHub App (null: not offered). */
  appStatus: GithubAppStatus | null
  visibility: GithubVisibility
  onVisibilityChange: (visibility: GithubVisibility) => void
  onAppStatusChange: () => void
  /** Studio: how the person's trip to GitHub to connect it ended, when they just came back from it. */
  githubReturn: 'connected' | 'failed' | 'cancelled' | null
  onChooseFolder: () => void
  onChooseZip: (file: File) => void
  onCloneGithub: (privateRepository: boolean) => void
}) {
  const t = useT().projects
  return (
    <section className="flex w-full flex-col gap-5">
      <header className="flex flex-col gap-1">
        <h2 className="m-0 text-[20px] font-semibold tracking-[-0.2px]">{t.sourceTitle}</h2>
        <span className="text-[14px] text-body">{studio ? t.sourceHintStudio : t.sourceHint}</span>
      </header>
      <SourceTabs kind={kind} studio={studio} onChange={onKindChange} disabled={busy !== null} />
      <div role="tabpanel" id={`import-source-panel-${kind}`} aria-labelledby={`import-source-tab-${kind}`} className="flex flex-col gap-4">
        {kind === 'folder' && <FolderPanel busy={busy} disabled={disabled} onChooseFolder={onChooseFolder} />}
        {kind === 'zip' && <ZipPanel busy={busy} uploadingName={cloningRepository} disabled={disabled} onChooseZip={onChooseZip} />}
        {kind === 'github' && githubReturn === 'connected' && appStatus && appStatus.installations.length > 0 && (
          <p role="status" className="m-0 flex items-center gap-2 rounded-xl border border-brand-line bg-brand-tint p-3 text-[13px] text-ink">
            <Icon name="check" size={16} className="shrink-0 text-brand" />
            {t.githubReturnConnected}
          </p>
        )}
        {kind === 'github' && (githubReturn === 'failed' || githubReturn === 'cancelled') && <ImportNotice title={t.githubReturn[githubReturn].title} hint={t.githubReturn[githubReturn].hint} />}
        {kind === 'github' && (
          <GithubPanel
            fields={fields}
            onFieldsChange={onFieldsChange}
            busy={busy}
            disabled={disabled}
            studio={studio}
            appStatus={appStatus}
            visibility={visibility}
            onVisibilityChange={onVisibilityChange}
            onAppStatusChange={onAppStatusChange}
            onSubmit={onCloneGithub}
            onUseZip={() => onKindChange('zip')}
          />
        )}
        {busy === 'cloning' && cloningRepository && <BusyLine title={t.githubCopying(cloningRepository)} hint={t.githubCopyingHint} />}
        {busy === 'reading' && <BusyLine title={t.reading} />}
        {failure && busy === null && <ImportNotice title={failure.title} hint={failure.hint} detail={failure.detail} />}
      </div>
    </section>
  )
}
