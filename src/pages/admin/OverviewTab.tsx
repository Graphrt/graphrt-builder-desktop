import { Link } from 'react-router-dom'
import { listOnlineRuns } from '@/api/deploy'
import { listTeamSecrets } from '@/api/adminTeam'
import { getUsageSummary } from '@/api/usageSummary'
import { Badge, LinkButton } from '@/components/ui'
import { useAgentNames } from '@/hooks/useAgentNames'
import { useAsyncData } from '@/hooks/useAsyncData'
import { useRuns } from '@/hooks/useRuns'
import { describeError } from '@/lib/agentDisplay'
import { connectionsTabPath, failedRunsPath, routePaths } from '@/routes'
import { formatTokenCount, startOfLocalMonth } from '@/pages/home-dashboard/monthlyUsage'
import { toOnlineRunRecord } from '@/pages/runs/onlineRuns'
import { toRunRecord } from '@/pages/runs/runViewModel'
import { formatSavedAt } from '@/pages/version-history/formatSavedAt'
import { formatNumber, useT } from '@/i18n'
import { AdminCard, AdminLoadError, StatCard } from './AdminParts'
import { buildAdminOverview } from './overviewNumbers'

/** The panel of the latest failed runs; each row opens that run in Runs. */
function FailedRunsPanel({ runs }: { runs: ReturnType<typeof buildAdminOverview>['latestFailed'] }) {
  const t = useT().admin.overview
  return (
    <AdminCard
      title={t.failedRunsTitle}
      actions={
        <LinkButton to={failedRunsPath} variant="secondary" size="sm">
          {t.seeAllFailed}
        </LinkButton>
      }
    >
      {runs.length === 0 ? (
        <p className="m-0 text-muted">{t.failedRunsEmpty}</p>
      ) : (
        <ul className="m-0 flex list-none flex-col p-0">
          {runs.map((run) => (
            <li key={run.id} className="flex items-center gap-3 border-b border-chip py-2.5 last:border-b-0">
              <Badge tone="danger">{run.when}</Badge>
              <span className="flex min-w-0 flex-[1_1_0] flex-col">
                <span className="truncate font-medium">{run.agentName}</span>
                <span className="truncate text-[12px] text-muted" title={run.resultTitle ?? run.result}>
                  {run.result}
                </span>
              </span>
              <Link to={`${routePaths.runs}?runId=${encodeURIComponent(run.id)}`} className="shrink-0 font-medium">
                {t.openRun}
              </Link>
            </li>
          ))}
        </ul>
      )}
    </AdminCard>
  )
}

/** Names of the team's secrets, who changed them and when. Never a value. */
function SecretsPanel() {
  const t = useT().admin
  const secrets = useAsyncData(() => listTeamSecrets(), [])
  return (
    <AdminCard
      title={t.overview.secretsTitle}
      intro={t.overview.secretsIntro}
      actions={
        <LinkButton to={connectionsTabPath('secrets')} variant="secondary" size="sm">
          {t.overview.manageSecrets}
        </LinkButton>
      }
    >
      {secrets.error && <AdminLoadError error={secrets.error} onRetry={() => void secrets.reload()} />}
      {!secrets.error && secrets.data === null && <p className="m-0 text-muted">{t.loading}</p>}
      {secrets.data?.length === 0 && <p className="m-0 text-muted">{t.overview.secretsEmpty}</p>}
      {secrets.data && secrets.data.length > 0 && (
        <ul className="m-0 flex list-none flex-col p-0">
          {secrets.data.map((secret) => {
            const when = formatSavedAt(new Date(secret.updatedMs).toISOString())
            return (
              <li key={secret.name} className="flex flex-wrap items-baseline justify-between gap-x-4 gap-y-0.5 border-b border-chip py-2.5 last:border-b-0">
                <span className="font-medium">{secret.name}</span>
                <span className="text-[13px] text-muted">{secret.updatedBy ? t.overview.secretsChangedBy(secret.updatedBy, when) : t.overview.secretsChangedAt(when)}</span>
              </li>
            )
          })}
        </ul>
      )}
    </AdminCard>
  )
}

/** Overview: runs and tokens this month, runs failed today, the latest failures and the secrets. */
export function OverviewTab() {
  const t = useT().admin
  const monthStart = startOfLocalMonth().toISOString()
  const usage = useAsyncData(() => getUsageSummary(monthStart), [monthStart])
  const localRuns = useRuns()
  const online = useAsyncData(() => listOnlineRuns(), [])
  const getAgentName = useAgentNames()

  const loadError = usage.error ?? localRuns.error
  const isLoading = (usage.data === null || localRuns.data === null) && !loadError
  const records = [...(localRuns.data ?? []).map((run) => toRunRecord(run, getAgentName(run.agentId))), ...(online.data?.runs ?? []).map((run) => toOnlineRunRecord(run))]
  const overview = buildAdminOverview(usage.data, records)
  const noValue = isLoading ? '…' : '–'

  return (
    <div className="flex flex-col gap-4">
      {loadError && (
        <AdminLoadError
          error={loadError}
          onRetry={() => {
            void usage.reload()
            localRuns.reload()
          }}
        />
      )}
      <div className="grid grid-cols-[repeat(auto-fit,minmax(300px,1fr))] gap-4">
        <StatCard label={t.overview.runsThisMonth} value={overview.runsThisMonth === null ? noValue : formatNumber(overview.runsThisMonth)} detail={t.overview.runsThisMonthDetail} />
        <StatCard
          label={t.overview.tokensThisMonth}
          value={overview.tokensThisMonth === null ? noValue : formatTokenCount(overview.tokensThisMonth)}
          detail={overview.runsThisMonth === null ? t.loading : t.overview.tokensThisMonthDetail(overview.runsWithTokens)}
        />
        <StatCard
          label={t.overview.failedToday}
          value={localRuns.data === null ? noValue : formatNumber(overview.failedToday)}
          detail={overview.failedToday === 0 && localRuns.data !== null ? t.overview.failedTodayNone : t.overview.failedTodayDetail}
        />
      </div>
      <div className="grid grid-cols-[repeat(auto-fit,minmax(380px,1fr))] gap-4">
        <FailedRunsPanel runs={overview.latestFailed} />
        <SecretsPanel />
      </div>
      {online.error && <p role="status" className="m-0 text-[13px] text-amber-strong">{t.couldNotLoad(describeError(online.error))}</p>}
    </div>
  )
}
