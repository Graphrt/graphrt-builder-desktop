import { useId, useRef, useState, type FormEvent } from 'react'
import { Button, Icon, Spinner, joinClassNames, type IconName } from '@/components/ui'
import { useT } from '@/i18n'
import { ImportNotice } from './ImportNotice'
import { githubFieldProblem, parseGithubRepository } from './githubSource'

export type SourceKind = 'folder' | 'github'

/** The three fields of "From GitHub", kept by the page so Back finds them filled. */
export interface GithubFields {
  repository: string
  branch: string
  subfolder: string
}

export const emptyGithubFields: GithubFields = { repository: '', branch: '', subfolder: '' }

/** What step 1 is doing: opening the picker, copying from GitHub, or reading the project. */
export type SourceBusy = 'cloning' | 'reading' | null

/** A problem shown in the step's card. */
export interface StepFailure {
  title: string
  hint?: string
  detail?: string | null
}

const inputClassNames =
  'box-border h-10 w-full min-w-0 rounded-[9px] border border-line-strong bg-surface px-3 text-[14px] text-ink outline-none placeholder:text-faint focus:border-ink disabled:opacity-60'
const labelClassNames = 'flex min-w-0 flex-col gap-1.5 text-[13px] font-medium text-ink'
const fieldClassNames = 'flex min-w-0 flex-col gap-1.5'

/** From this computer / From GitHub. */
function SourceTabs({ kind, onChange, disabled }: { kind: SourceKind; onChange: (kind: SourceKind) => void; disabled: boolean }) {
  const t = useT().projects
  const tabs: Array<{ key: SourceKind; label: string; icon: IconName }> = [
    { key: 'folder', label: t.sourceFolder, icon: 'monitor' },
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
    <div role="status" className="flex items-center gap-3 rounded-xl border border-brand-line bg-brand-tint p-3">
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
    <div className="flex flex-col items-start gap-4 rounded-xl border border-dashed border-line-heavy bg-subtle p-5 sm:flex-row sm:items-center">
      <span aria-hidden="true" className="flex size-11 shrink-0 items-center justify-center rounded-full bg-brand-soft text-brand">
        <Icon name="upload" size={20} />
      </span>
      <span className="flex min-w-0 flex-1 flex-col gap-0.5">
        <span className="font-semibold text-ink">{t.chooseFolderTitle}</span>
        <span className="text-[13px] text-body">{t.chooseFolderHint}</span>
      </span>
      <Button onClick={onChooseFolder} disabled={disabled || busy !== null} className="shrink-0">
        {t.chooseFolder}
      </Button>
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
  onSubmit,
}: {
  fields: GithubFields
  onFieldsChange: (fields: GithubFields) => void
  busy: SourceBusy
  disabled: boolean
  onSubmit: () => void
}) {
  const t = useT().projects
  const ids = useId()
  const repositoryInput = useRef<HTMLInputElement>(null)
  /** The branch and folder the address's link gave last, so a typed option is never overwritten. */
  const linkOptions = useRef(linkOptionsOf(fields.repository))
  const [showProblem, setShowProblem] = useState(false)
  const [optionsOpen, setOptionsOpen] = useState(fields.branch !== '' || fields.subfolder !== '')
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
    onSubmit()
  }

  const repositoryProblemId = `${ids}-repository-problem`
  const optionsProblemId = `${ids}-options-problem`
  return (
    <form noValidate onSubmit={submit} className="flex flex-col gap-4">
      <div className={fieldClassNames}>
        <label htmlFor={`${ids}-repository`} className="text-[13px] font-medium text-ink">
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
          <span id={repositoryProblemId} className="text-[12px] text-danger">
            {t.githubInvalid.invalid_url}
          </span>
        ) : (
          <span id={`${ids}-repository-hint`} className="text-[12px] text-muted">
            {t.githubRepositoryHint}
          </span>
        )}
      </div>
      <details open={optionsOpen} onToggle={(event) => setOptionsOpen(event.currentTarget.open)} className="group rounded-xl border border-line">
        <summary className="flex cursor-pointer list-none items-center gap-2 px-3 py-2.5 text-[13px] font-medium text-ink [&::-webkit-details-marker]:hidden">
          <Icon name="chevronRight" size={16} className="text-muted transition-transform group-open:rotate-90" />
          {t.githubMoreOptions}
        </summary>
        <div className="flex flex-col gap-3 border-t border-line p-3">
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
            <span id={optionsProblemId} className="text-[12px] text-danger">
              {t.githubInvalid[visibleProblem]}
            </span>
          )}
        </div>
      </details>
      <p className="m-0 flex items-start gap-2 text-[13px] text-body">
        <Icon name="info" size={16} className="mt-0.5 shrink-0 text-muted" />
        <span>{t.githubPrivateNote}</span>
      </p>
      <div>
        <Button type="submit" disabled={locked || fields.repository.trim() === ''}>
          {t.githubCopy}
          <Icon name="arrowRight" size={16} />
        </Button>
      </div>
    </form>
  )
}

/**
 * Step 1: where the project is. A folder on this computer (the system picker) or a GitHub
 * repository (copied by the app, see `cloneGithubProject`); both end in the same Check step.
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
  onChooseFolder,
  onCloneGithub,
}: {
  kind: SourceKind
  onKindChange: (kind: SourceKind) => void
  fields: GithubFields
  onFieldsChange: (fields: GithubFields) => void
  busy: SourceBusy
  /** "owner/repo" while it is being copied. */
  cloningRepository: string | null
  failure: StepFailure | null
  /** Not the desktop app: nothing can be read. */
  disabled: boolean
  onChooseFolder: () => void
  onCloneGithub: () => void
}) {
  const t = useT().projects
  return (
    <section className="flex w-full flex-col gap-5">
      <header className="flex flex-col gap-1">
        <h2 className="m-0 text-[18px] font-semibold">{t.sourceTitle}</h2>
        <span className="text-[13px] text-body">{t.sourceHint}</span>
      </header>
      <SourceTabs kind={kind} onChange={onKindChange} disabled={busy !== null} />
      <div role="tabpanel" id={`import-source-panel-${kind}`} aria-labelledby={`import-source-tab-${kind}`} className="flex flex-col gap-4">
        {kind === 'folder' ? (
          <FolderPanel busy={busy} disabled={disabled} onChooseFolder={onChooseFolder} />
        ) : (
          <GithubPanel fields={fields} onFieldsChange={onFieldsChange} busy={busy} disabled={disabled} onSubmit={onCloneGithub} />
        )}
        {busy === 'cloning' && cloningRepository && <BusyLine title={t.githubCopying(cloningRepository)} hint={t.githubCopyingHint} />}
        {busy === 'reading' && <BusyLine title={t.reading} />}
        {failure && busy === null && <ImportNotice title={failure.title} hint={failure.hint} detail={failure.detail} />}
      </div>
    </section>
  )
}
