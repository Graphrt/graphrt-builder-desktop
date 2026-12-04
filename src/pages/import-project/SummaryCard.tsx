import { useState, type ReactNode } from 'react'
import { Link } from 'react-router-dom'
import { Button, Icon, StatusDot, joinClassNames } from '@/components/ui'
import type { CredentialNeed, EnvFileResult, ProjectSummary } from '@/api/projectTypes'
import type { ModelProvider } from '@/api/types'
import { canPickProjectFolder, useProjectEnvFile as applyProjectEnvFile } from '@/api/projects'
import { useT } from '@/i18n'
import { describeError } from '@/lib/agentDisplay'
import { modelProviderNames } from '@/lib/settings'
import { connectionsTabPath } from '@/routes'
import { pluginsToInstall } from './importSteps'
import { NeededPluginsList } from './NeededPluginsList'

/** Where a project from GitHub came from, for the Check step's heading. */
export interface GithubOrigin {
  /** "owner/repo", or the zip's file name. */
  repository: string
  branch: string | null
  /** An uploaded zip (Studio) instead of a GitHub repository. */
  zip?: boolean
}

/** A labelled section of the summary card. */
function Section({ title, children, bare = false }: { title: string; children: ReactNode; /** Inside a grid of sections that has its own line above. */ bare?: boolean }) {
  return (
    <section className={joinClassNames('flex min-w-0 flex-col gap-2', !bare && 'border-t border-line pt-4 first:border-t-0 first:pt-0')}>
      <h3 className="m-0 text-[14px] font-semibold text-ink">{title}</h3>
      {children}
    </section>
  )
}

function credentialLabel(need: CredentialNeed, t: ReturnType<typeof useT>['projects']): string {
  if (need.kind === 'model_provider') return t.modelProvider(modelProviderNames[need.id as ModelProvider] ?? need.id)
  return `${t.secretValue}: ${need.id}`
}

/** Why the app does not apply a setting of graphrt.yaml (docs/import-project.md). */
function unusedSettingReason(key: string, t: ReturnType<typeof useT>['projects']): string {
  const reasons: Record<string, string> = {
    providers: t.unusedProviders,
    mcp: t.unusedMcp,
    knowledge: t.unusedKnowledge,
    model: t.unusedModel,
    trust_plugins: t.unusedTrustPlugins,
    default_plugins: t.unusedDefaultPlugins,
    'run.max_cost_per_run': t.unusedMaxCost,
  }
  return `${key}: ${reasons[key] ?? t.unusedOther}`
}

/** What the project needs, with "Use this file" when graphrt.yaml names a credential file. */
function CredentialsSection({
  summary,
  onEnvFileUsed,
}: {
  summary: ProjectSummary
  onEnvFileUsed: () => void
}) {
  const t = useT().projects
  const [consent, setConsent] = useState(false)
  const [busy, setBusy] = useState(false)
  const [result, setResult] = useState<EnvFileResult | null>(null)
  const [error, setError] = useState<string | null>(null)
  const missing = summary.credentials.filter((need) => !need.ready)
  const main = summary.main
  if (summary.credentials.length === 0) return null

  async function useFile() {
    if (!main) return
    setBusy(true)
    setError(null)
    try {
      setResult(await applyProjectEnvFile(summary.folder, main.file))
      onEnvFileUsed()
    } catch (useError) {
      setError(describeError(useError))
    } finally {
      setBusy(false)
    }
  }

  return (
    <Section title={t.credentials}>
      <ul className="m-0 flex list-none flex-col gap-1.5 p-0">
        {summary.credentials.map((need) => (
          <li key={`${need.kind}:${need.id}`} className="flex flex-wrap items-center gap-2">
            <StatusDot tone={need.ready ? 'ok' : 'amber'} />
            <span className="font-medium">{credentialLabel(need, t)}</span>
            <span className="text-[13px] text-muted">{need.envNames.join(', ')}</span>
            <span className="text-[13px] text-ink-2">{need.ready ? t.credentialReady : t.credentialMissing}</span>
          </li>
        ))}
      </ul>
      {missing.length > 0 && (
        <div className="flex flex-col gap-2 rounded-xl bg-canvas p-3">
          {summary.envFile?.exists ? (
            <>
              <span className="font-medium">{t.envFileTitle}</span>
              <label className="flex items-start gap-2">
                <input type="checkbox" className="mt-1 accent-ink" checked={consent} onChange={(event) => setConsent(event.target.checked)} />
                <span>{t.envFileConsent(summary.envFile.path)}</span>
              </label>
              <span className="text-[13px] text-ink-2">{t.envFileHint}</span>
              <div>
                <Button variant="secondary" size="sm" disabled={!consent || busy} onClick={() => void useFile()}>
                  {busy ? t.usingEnvFile : t.useEnvFile}
                </Button>
              </div>
            </>
          ) : (
            summary.envFile && <span className="text-[13px] text-ink-2">{t.envFileMissing(summary.envFile.path)}</span>
          )}
          {result && result.saved.length > 0 && <span role="status" className="text-[13px] text-ok-strong">{t.envFileSaved(result.saved.join(', '))}</span>}
          {result && result.missing.length > 0 && <span className="text-[13px] text-ink-2">{t.envFileMissingNames(result.missing.join(', '))}</span>}
          {result?.azureCheck && <span role="alert" className="text-[13px] text-danger">{t.envFileAzureFailed}</span>}
          {error && <span role="alert" className="text-[13px] text-danger">{error}</span>}
          <Link to={connectionsTabPath('models')} className="text-[13px]">
            {t.setUpInConnections}
          </Link>
        </div>
      )}
    </Section>
  )
}

/** Step 2 in the wizard card: what the import makes and needs. */
export function SummaryCard({
  summary,
  github,
  pluginsApproved,
  onApprovePlugins,
  onPickMain,
  onRefresh,
  children,
}: {
  summary: ProjectSummary
  /** Set when the project came from GitHub: shown instead of the copy's folder. */
  github: GithubOrigin | null
  pluginsApproved: boolean
  onApprovePlugins: (approved: boolean) => void
  onPickMain: (file: string) => void
  onRefresh: () => void
  /** The step's error and buttons, under a line at the bottom of the card. */
  children?: ReactNode
}) {
  const t = useT().projects
  const toInstall = pluginsToInstall(summary)
  return (
    <section className="flex w-full flex-col gap-5">
      <header className="flex flex-col gap-1">
        <h2 className="m-0 text-[20px] font-semibold tracking-[-0.2px]">{github ? github.repository : summary.folderName}</h2>
        <span className="text-[12px] break-all text-muted">
          {github?.zip ? t.fromZip(github.repository) : github ? (github.branch ? t.fromGithubBranch(github.repository, github.branch) : t.fromGithub(github.repository)) : summary.folder}
        </span>
        {github && (
          <p className="m-0 mt-2 flex items-start gap-2 rounded-xl border border-brand-line bg-brand-tint p-3 text-[13px] text-body">
            <Icon name="info" size={16} className="mt-0.5 shrink-0 text-brand" />
            <span>{github.zip || !canPickProjectFolder() ? t.serverCopyNote : t.githubCopyNote}</span>
          </p>
        )}
      </header>
      {summary.problems.length === 0 && (
        <p role="status" className="m-0 flex items-center gap-2 rounded-xl border border-brand-line bg-brand-tint p-3 text-[13px] text-ink">
          <span aria-hidden="true" className="flex size-5 shrink-0 items-center justify-center rounded-full bg-teal text-ink">
            <Icon name="check" size={12} strokeWidth={3} />
          </span>
          {t.checkOk}
        </p>
      )}
      <Section title={t.mainWorkflow}>
        {summary.main === null || summary.mainChoices.length > 1 ? (
          <fieldset className="m-0 flex flex-col gap-1.5 border-0 p-0">
            <legend className="mb-1 text-ink-2">{t.pickMain}</legend>
            {summary.mainChoices.map((choice) => (
              <label key={choice.file} className="flex items-center gap-2">
                <input type="radio" name="main" className="accent-ink" checked={summary.main?.file === choice.file} onChange={() => onPickMain(choice.file)} />
                <span className="font-medium">{choice.name ?? choice.file}</span>
                <span className="text-[13px] text-muted">{choice.file}</span>
              </label>
            ))}
          </fieldset>
        ) : (
          <div className="flex flex-col">
            <span className="font-medium">{summary.main.name ?? summary.main.file}</span>
            <span className="text-[13px] text-muted">{summary.main.file}</span>
            {summary.main.description && <span className="text-body">{summary.main.description}</span>}
          </div>
        )}
      </Section>
      {summary.main && (
        <>
          <div className="grid grid-cols-1 gap-5 border-t border-line pt-4 sm:grid-cols-2">
            <Section title={t.subWorkflows} bare>
              <span className="text-body">{summary.subWorkflows.length > 0 ? summary.subWorkflows.join(', ') : t.none}</span>
            </Section>
            {summary.promptFiles.length > 0 && (
              <Section title={t.promptFiles} bare>
                <span className="text-body">{summary.promptFiles.join(', ')}</span>
                <span className="text-[13px] text-body">{t.promptFilesNote}</span>
              </Section>
            )}
          </div>
          {summary.neededPlugins.length > 0 && (
            <Section title={t.neededPlugins}>
              <NeededPluginsList plugins={summary.neededPlugins} />
            </Section>
          )}
          {summary.plugins.length > 0 && (
            <Section title={t.plugins}>
              <ul className="m-0 flex list-none flex-col gap-1.5 p-0">
                {summary.plugins.map((plugin) => (
                  <li key={plugin.folder} className="flex flex-wrap items-center gap-2">
                    <StatusDot tone={plugin.problem ? 'amber' : plugin.approved ? 'ok' : 'paused'} />
                    <span className="font-medium">{plugin.name}</span>
                    <span className="text-[13px] text-muted">{plugin.version}</span>
                    <span className="text-[13px] text-ink-2">
                      {!plugin.used ? t.pluginNotUsed : plugin.approved ? t.pluginReady : plugin.environment ? t.pluginEnvironment(plugin.environment) : t.pluginRuns(plugin.command)}
                    </span>
                  </li>
                ))}
              </ul>
              {toInstall.length > 0 && (
                <label className="flex items-start gap-2 rounded-xl bg-canvas p-3">
                  <input type="checkbox" className="mt-1 accent-ink" checked={pluginsApproved} onChange={(event) => onApprovePlugins(event.target.checked)} />
                  <span className="flex flex-col gap-1">
                    <span className="font-medium">{t.approvePlugins}</span>
                    <span className="text-[13px] text-ink-2">{t.approvePluginsHint}</span>
                  </span>
                </label>
              )}
            </Section>
          )}
          <CredentialsSection summary={summary} onEnvFileUsed={onRefresh} />
        </>
      )}
      {summary.modelOverride && <p className="m-0 text-[13px] text-body">{t.modelOverride(summary.modelOverride)}</p>}
      {summary.unusedSettings.length > 0 && (
        <div className="flex flex-col gap-1 text-[12px] text-ink-2">
          <span>{t.unusedSettings(summary.unusedSettings.join(', '))}</span>
          <ul className="m-0 flex flex-col gap-0.5 pl-5">
            {summary.unusedSettings.map((key) => (
              <li key={key}>{unusedSettingReason(key, t)}</li>
            ))}
          </ul>
        </div>
      )}
      {summary.problems.length > 0 && (
        <div role="alert" className="flex flex-col gap-1 rounded-xl border border-danger-line bg-danger-tint p-3">
          <span className="font-semibold text-danger">{t.problemsTitle}</span>
          <ul className="m-0 flex flex-col gap-1 pl-5">
            {summary.problems.map((problem) => (
              <li key={problem}>{problem}</li>
            ))}
          </ul>
        </div>
      )}
      {children && <footer className="flex flex-col gap-3 border-t border-line pt-5">{children}</footer>}
    </section>
  )
}
