import { useCallback, useEffect, useId, useState } from 'react'
import { Button, Icon, Spinner } from '@/components/ui'
import type { GithubAppRepositories, GithubAppStatus } from '@/api/projectTypes'
import { disconnectGithubApp, githubAppRepositories } from '@/api/projects'
import { useT } from '@/i18n'
import { describeError } from '@/lib/agentDisplay'
import { ImportNotice } from './ImportNotice'

const selectClassNames =
  'box-border h-11 w-full min-w-0 rounded-[9px] border border-line-heavy bg-surface px-3 text-[14px] text-ink outline-none focus:border-brand focus:ring-2 focus:ring-brand-line disabled:opacity-60'

/** What the team has not connected yet: what connecting means, in three lines, and the button. */
function ConnectCard({ status }: { status: GithubAppStatus }) {
  const t = useT().projects
  const points = [t.privateReadOnly, t.privateYouChoose, t.privateNoSecret]
  return (
    <div className="flex flex-col gap-4 rounded-xl border border-line bg-subtle p-5">
      <div className="flex flex-col gap-1">
        <h3 className="m-0 text-[16px] font-semibold text-ink">{t.privateTitle}</h3>
        <p className="m-0 text-[13px] text-body">{t.privateIntro}</p>
      </div>
      <ul className="m-0 flex list-none flex-col gap-2 p-0">
        {points.map((point) => (
          <li key={point} className="flex items-start gap-2 text-[13px] text-body">
            <span aria-hidden="true" className="mt-0.5 flex size-4 shrink-0 items-center justify-center rounded-full bg-brand-soft text-brand">
              <Icon name="check" size={10} strokeWidth={3} />
            </span>
            {point}
          </li>
        ))}
      </ul>
      {status.canConnect && status.connectUrl ? (
        <div>
          <Button onClick={() => window.location.assign(status.connectUrl ?? '/')}>
            <Icon name="link" size={16} />
            {t.privateConnect}
          </Button>
        </div>
      ) : (
        <p className="m-0 flex items-center gap-2 text-[13px] text-ink-2">
          <Icon name="info" size={16} className="shrink-0 text-muted" />
          {t.privateOwnerOnly}
        </p>
      )}
    </div>
  )
}

/**
 * "Private repository" in Studio: the team connects the Graphrt GitHub App (read-only, on the
 * repositories the person chose on GitHub); then a repository is picked from the list the
 * server reads, not typed. No password or token goes through the page.
 */
export function PrivateRepoPanel({
  status,
  repository,
  onRepositoryChange,
  onStatusChange,
  disabled,
}: {
  status: GithubAppStatus
  /** The chosen "owner/repo" (empty: none yet). */
  repository: string
  onRepositoryChange: (repository: string, defaultBranch: string) => void
  /** The connection changed (disconnected): the page reads the status again. */
  onStatusChange: () => void
  disabled: boolean
}) {
  const t = useT().projects
  const ids = useId()
  const connected = status.installations.length > 0
  const [list, setList] = useState<GithubAppRepositories | null>(null)
  const [listError, setListError] = useState<string | null>(null)
  const [loading, setLoading] = useState(connected)
  const [disconnecting, setDisconnecting] = useState(false)
  const [disconnectError, setDisconnectError] = useState<string | null>(null)

  const load = useCallback(async () => {
    setLoading(true)
    setListError(null)
    try {
      setList(await githubAppRepositories())
    } catch (error) {
      setListError(describeError(error))
    } finally {
      setLoading(false)
    }
  }, [])

  useEffect(() => {
    if (connected) void load()
  }, [connected, load])

  async function disconnect() {
    setDisconnecting(true)
    setDisconnectError(null)
    try {
      await disconnectGithubApp()
      onRepositoryChange('', '')
      onStatusChange()
    } catch (error) {
      setDisconnectError(describeError(error))
    } finally {
      setDisconnecting(false)
    }
  }

  if (!connected) return <ConnectCard status={status} />

  const accounts = status.installations.map((installation) => installation.account).join(', ')
  const manageUrl = status.installations[0]?.manageUrl
  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-2 rounded-xl border border-brand-line bg-brand-tint p-3.5 text-[13px]">
        <span className="flex min-w-0 items-center gap-2 font-medium text-ink">
          <span aria-hidden="true" className="flex size-5 shrink-0 items-center justify-center rounded-full bg-teal text-ink">
            <Icon name="check" size={12} strokeWidth={3} />
          </span>
          <span className="min-w-0 break-words">{t.privateConnected(accounts)}</span>
        </span>
        <span className="flex flex-wrap items-center gap-3">
          {manageUrl && (
            <a href={manageUrl} target="_blank" rel="noreferrer noopener">
              {t.privateManage}
            </a>
          )}
          {status.canConnect && (
            <Button variant="ghost" size="sm" onClick={() => void disconnect()} disabled={disconnecting || disabled}>
              {disconnecting ? t.privateDisconnecting : t.privateDisconnect}
            </Button>
          )}
        </span>
      </div>
      {disconnectError && <ImportNotice title={t.privateDisconnectFailed} hint={disconnectError} />}
      <div className="flex min-w-0 flex-col gap-1.5">
        <label htmlFor={`${ids}-repository`} className="text-[13px] font-semibold text-ink">
          {t.privateRepository}
        </label>
        {loading ? (
          <div role="status" className="flex h-11 items-center gap-3 rounded-[9px] border border-line-heavy bg-subtle px-3 text-[14px] text-body">
            <Spinner />
            {t.privateRepositoriesLoading}
          </div>
        ) : list && list.repositories.length > 0 ? (
          <select
            id={`${ids}-repository`}
            value={repository}
            disabled={disabled}
            onChange={(event) => {
              const chosen = list.repositories.find((candidate) => candidate.fullName === event.target.value)
              onRepositoryChange(event.target.value, chosen?.defaultBranch ?? '')
            }}
            className={selectClassNames}
          >
            <option value="">{t.privateChooseRepository}</option>
            {list.repositories.map((candidate) => (
              <option key={candidate.fullName} value={candidate.fullName}>
                {candidate.private ? t.privateRepositoryPrivate(candidate.fullName) : candidate.fullName}
              </option>
            ))}
          </select>
        ) : null}
        {!loading && list && list.repositories.length === 0 && <p className="m-0 text-[13px] text-body">{t.privateRepositoriesEmpty}</p>}
        {!loading && list?.truncated && <span className="text-[13px] text-body">{t.privateRepositoriesTruncated}</span>}
        {!loading && !listError && <span className="text-[13px] text-body">{t.privateRepositoryHint}</span>}
        {listError && <ImportNotice title={t.privateRepositoriesFailed} hint={listError} />}
        {!loading && (
          <div>
            <Button variant="ghost" size="sm" onClick={() => void load()} disabled={disabled}>
              <Icon name="refresh" size={14} />
              {t.privateRefresh}
            </Button>
          </div>
        )}
      </div>
    </div>
  )
}
