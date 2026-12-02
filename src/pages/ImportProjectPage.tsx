import { useState, type ReactNode } from 'react'
import { Link } from 'react-router-dom'
import { AppShell, PageFrame, PageTitleBlock } from '@/components/layout'
import { Button, Card, Icon, LinkButton, Spinner, StatusDot, joinClassNames } from '@/components/ui'
import type { CredentialNeed, EnvFileResult, ProjectSummary } from '@/api/projectTypes'
import type { Agent, ModelProvider } from '@/api/types'
import {
  canImportProjects,
  importProject,
  inspectProjectFolder,
  linkProjectPlugin,
  prepareProjectPluginEnvironment,
  pickProjectFolder,
  useProjectEnvFile as applyProjectEnvFile,
} from '@/api/projects'
import { notifyAgentsChanged } from '@/hooks/useAgents'
import { useT } from '@/i18n'
import { describeError } from '@/lib/agentDisplay'
import { modelProviderNames } from '@/lib/settings'
import { agentPath, connectionsTabPath } from '@/routes'
import { canImport, pluginsToInstall, runImport, type ProgressStep } from './import-project/importSteps'
import { NeededPluginsList } from './import-project/NeededPluginsList'

type Stage = 'folder' | 'check' | 'import'

/** Folder › Check › Import, the steps of the wizard. */
function StepRow({ stage }: { stage: Stage }) {
  const t = useT().projects
  const stages: Array<{ key: Stage; label: string }> = [
    { key: 'folder', label: t.stepFolder },
    { key: 'check', label: t.stepCheck },
    { key: 'import', label: t.stepImport },
  ]
  const current = stages.findIndex((candidate) => candidate.key === stage)
  return (
    <ol className="m-0 flex list-none flex-wrap gap-2 p-0">
      {stages.map((candidate, index) => (
        <li
          key={candidate.key}
          aria-current={index === current ? 'step' : undefined}
          className={joinClassNames(
            'flex h-8 items-center gap-2 rounded-full px-3 text-[13px]',
            index === current ? 'bg-ink font-semibold text-inverse' : index < current ? 'bg-canvas text-ink' : 'bg-canvas text-muted',
          )}
        >
          {index < current ? <Icon name="check" size={14} /> : <span>{index + 1}</span>}
          {candidate.label}
        </li>
      ))}
    </ol>
  )
}

/** A labelled section of the summary card. */
function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="flex flex-col gap-2 border-t border-line pt-4 first:border-t-0 first:pt-0">
      <h2 className="m-0 text-[14px] font-semibold">{title}</h2>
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
            <span className="text-[12px] text-muted">{need.envNames.join(', ')}</span>
            <span className="text-[12px] text-ink-2">{need.ready ? t.credentialReady : t.credentialMissing}</span>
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
              <span className="text-[12px] text-ink-2">{t.envFileHint}</span>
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

/** The wide card of step 2: what the import makes and needs. */
function SummaryCard({
  summary,
  pluginsApproved,
  onApprovePlugins,
  onPickMain,
  onRefresh,
}: {
  summary: ProjectSummary
  pluginsApproved: boolean
  onApprovePlugins: (approved: boolean) => void
  onPickMain: (file: string) => void
  onRefresh: () => void
}) {
  const t = useT().projects
  const toInstall = pluginsToInstall(summary)
  return (
    <Card className="flex w-full max-w-[880px] flex-col gap-4 p-6">
      <div className="flex flex-wrap items-baseline justify-between gap-2">
        <span className="text-[18px] font-semibold">{summary.folderName}</span>
        <span className="text-[12px] text-muted">{summary.folder}</span>
      </div>
      <Section title={t.mainWorkflow}>
        {summary.main === null || summary.mainChoices.length > 1 ? (
          <fieldset className="m-0 flex flex-col gap-1.5 border-0 p-0">
            <legend className="mb-1 text-ink-2">{t.pickMain}</legend>
            {summary.mainChoices.map((choice) => (
              <label key={choice.file} className="flex items-center gap-2">
                <input type="radio" name="main" className="accent-ink" checked={summary.main?.file === choice.file} onChange={() => onPickMain(choice.file)} />
                <span className="font-medium">{choice.name ?? choice.file}</span>
                <span className="text-[12px] text-muted">{choice.file}</span>
              </label>
            ))}
          </fieldset>
        ) : (
          <div className="flex flex-col">
            <span className="font-medium">{summary.main.name ?? summary.main.file}</span>
            <span className="text-[12px] text-muted">{summary.main.file}</span>
            {summary.main.description && <span className="text-body">{summary.main.description}</span>}
          </div>
        )}
      </Section>
      {summary.main && (
        <>
          <Section title={t.subWorkflows}>
            <span className="text-body">{summary.subWorkflows.length > 0 ? summary.subWorkflows.join(', ') : t.none}</span>
          </Section>
          {summary.promptFiles.length > 0 && (
            <Section title={t.promptFiles}>
              <span className="text-body">{summary.promptFiles.join(', ')}</span>
              <span className="text-[12px] text-ink-2">{t.promptFilesNote}</span>
            </Section>
          )}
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
                    <span className="text-[12px] text-muted">{plugin.version}</span>
                    <span className="text-[12px] text-ink-2">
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
                    <span className="text-[12px] text-ink-2">{t.approvePluginsHint}</span>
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
    </Card>
  )
}

/** Step 3: each plugin, then the agent, with its state. */
function ProgressList({ steps }: { steps: ProgressStep[] }) {
  const t = useT().projects
  return (
    <ul aria-label={t.stepImport} className="m-0 flex list-none flex-col gap-2 p-0">
      {steps.map((step) => (
        <li key={step.key} className="flex flex-col gap-0.5">
          <span className="flex items-center gap-2">
            {step.status === 'running' ? <Spinner /> : <StatusDot tone={step.status === 'done' ? 'ok' : step.status === 'failed' ? 'danger' : 'paused'} />}
            <span className="font-medium">{step.environment && step.plugin ? t.progressEnvironment(step.environment, step.plugin) : step.plugin ? t.progressPlugin(step.plugin) : t.progressAgent}</span>
            {step.status === 'done' && <span className="text-[12px] text-ok-strong">{t.progressDone}</span>}
            {step.status === 'failed' && <span className="text-[12px] text-danger">{t.progressFailed}</span>}
          </span>
          {step.environment && step.status === 'running' && <span className="pl-5 text-[13px] text-ink-2">{t.progressEnvironmentHint}</span>}
          {step.error && <span className="pl-5 text-[13px] text-danger">{step.error}</span>}
        </li>
      ))}
    </ul>
  )
}

/**
 * Import a project (Home › Agents › Import): choose a folder, see what it makes and needs,
 * approve its plugins, import. The main workflow becomes an agent that keeps reading the
 * folder before every run (see `src-tauri/src/projects`).
 */
export function ImportProjectPage() {
  const t = useT().projects
  const [stage, setStage] = useState<Stage>('folder')
  const [summary, setSummary] = useState<ProjectSummary | null>(null)
  const [reading, setReading] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [pluginsApproved, setPluginsApproved] = useState(false)
  const [steps, setSteps] = useState<ProgressStep[]>([])
  const [importing, setImporting] = useState(false)
  const [agent, setAgent] = useState<Agent | null>(null)

  async function read(folder: string, main?: string | null) {
    setReading(true)
    setError(null)
    try {
      setSummary(await inspectProjectFolder(folder, main))
      setStage('check')
    } catch (readError) {
      setError(describeError(readError))
    } finally {
      setReading(false)
    }
  }

  async function chooseFolder() {
    const folder = await pickProjectFolder(t.pickerTitle)
    if (!folder) return
    setPluginsApproved(false)
    await read(folder)
  }

  async function startImport() {
    const main = summary?.main
    if (!summary || !main) return
    setStage('import')
    setImporting(true)
    try {
      const made = await runImport(
        summary,
        {
          prepareEnvironment: (pluginFolder) => prepareProjectPluginEnvironment(summary.folder, main.file, pluginFolder),
          linkPlugin: (pluginFolder) => linkProjectPlugin(summary.folder, main.file, pluginFolder),
          makeAgent: () => importProject(summary.folder, main.file),
        },
        describeError,
        setSteps,
      )
      notifyAgentsChanged()
      setAgent(made)
    } catch {
      // The failed step says why.
    } finally {
      setImporting(false)
    }
  }

  const ready = summary !== null && canImport(summary, pluginsApproved)
  const credentialsMissing = summary?.credentials.some((need) => !need.ready) ?? false
  return (
    <AppShell agents={{ kind: 'list' }}>
      <PageFrame>
        <PageTitleBlock title={t.title} subtitle={t.subtitle} />
        <StepRow stage={stage} />
        {!canImportProjects() && <p className="m-0 text-ink-2">{t.desktopOnly}</p>}
        {stage === 'folder' && (
          <Card className="flex w-full max-w-[880px] flex-col items-start gap-3 p-6">
            <span className="text-[18px] font-semibold">{t.chooseFolderTitle}</span>
            <span className="text-body">{t.chooseFolderHint}</span>
            <Button onClick={() => void chooseFolder()} disabled={reading || !canImportProjects()}>
              <Icon name="upload" size={16} />
              {reading ? t.reading : t.chooseFolder}
            </Button>
          </Card>
        )}
        {stage === 'check' && summary && (
          <>
            <SummaryCard
              summary={summary}
              pluginsApproved={pluginsApproved}
              onApprovePlugins={setPluginsApproved}
              onPickMain={(file) => void read(summary.folder, file)}
              onRefresh={() => void read(summary.folder, summary.main?.file)}
            />
            <div className="flex flex-wrap gap-2">
              <Button disabled={!ready || reading} onClick={() => void startImport()}>
                {t.importAction}
                <Icon name="arrowRight" size={16} />
              </Button>
              <Button variant="secondary" onClick={() => void chooseFolder()} disabled={reading}>
                {t.chooseAnotherFolder}
              </Button>
            </div>
          </>
        )}
        {stage === 'import' && summary && (
          <Card className="flex w-full max-w-[880px] flex-col gap-4 p-6">
            <ProgressList steps={steps} />
            {agent && (
              <div role="status" className="flex flex-col gap-2 border-t border-line pt-4">
                <span className="text-[18px] font-semibold">{t.doneTitle(agent.name)}</span>
                <span className="text-body">{t.doneBody}</span>
                {credentialsMissing && <span className="text-ink-2">{t.credentialsStillMissing}</span>}
                <div>
                  <LinkButton to={agentPath('testRun', agent.id)} className="!text-inverse">
                    {t.openTest}
                  </LinkButton>
                </div>
              </div>
            )}
            {!agent && !importing && (
              <div className="flex gap-2">
                <Button variant="secondary" onClick={() => setStage('check')}>
                  <Icon name="arrowLeft" size={16} />
                  {t.stepCheck}
                </Button>
                <Button variant="ghost" onClick={() => void chooseFolder()}>
                  {t.chooseAnotherFolder}
                </Button>
              </div>
            )}
          </Card>
        )}
        {error && (
          <p role="alert" className="m-0 max-w-[880px] text-danger">
            {error}
          </p>
        )}
      </PageFrame>
    </AppShell>
  )
}
