import { useEffect, useRef, useState } from 'react'
import { AppShell, PageFrame, PageTitleBlock } from '@/components/layout'
import { Button, Card, Icon, LinkButton } from '@/components/ui'
import type { ProjectSummary } from '@/api/projectTypes'
import type { Agent } from '@/api/types'
import {
  canImportProjects,
  cloneGithubProject,
  discardGithubProject,
  importProject,
  inspectProjectFolder,
  linkProjectPlugin,
  prepareProjectPluginEnvironment,
  pickProjectFolder,
} from '@/api/projects'
import { notifyAgentsChanged } from '@/hooks/useAgents'
import { useT } from '@/i18n'
import { describeError } from '@/lib/agentDisplay'
import { agentPath } from '@/routes'
import { ImportNotice } from './import-project/ImportNotice'
import { ImportStepper, type ImportStage } from './import-project/ImportStepper'
import { ProgressList } from './import-project/ProgressList'
import { SourceStep, emptyGithubFields, type GithubFields, type SourceBusy, type SourceKind, type StepFailure } from './import-project/SourceStep'
import { SummaryCard, type GithubOrigin } from './import-project/SummaryCard'
import { parseGithubRepository } from './import-project/githubSource'
import { canImport, runImport, type ProgressStep } from './import-project/importSteps'

/**
 * Import a project (Home › Agents › Import): choose a folder on this computer or a GitHub
 * repository (copied into the app's data folder), see what it makes and needs, approve its
 * plugins, import. The main workflow becomes an agent that keeps reading the folder before every
 * run (see `src-tauri/src/projects`).
 */
export function ImportProjectPage() {
  const t = useT().projects
  const desktop = canImportProjects()
  const [stage, setStage] = useState<ImportStage>('folder')
  const [sourceKind, setSourceKind] = useState<SourceKind>('folder')
  const [githubFields, setGithubFields] = useState<GithubFields>(emptyGithubFields)
  const [sourceBusy, setSourceBusy] = useState<SourceBusy>(null)
  const [cloningRepository, setCloningRepository] = useState<string | null>(null)
  const [sourceFailure, setSourceFailure] = useState<StepFailure | null>(null)
  const [summary, setSummary] = useState<ProjectSummary | null>(null)
  const [githubOrigin, setGithubOrigin] = useState<GithubOrigin | null>(null)
  const [rereading, setRereading] = useState(false)
  const [checkError, setCheckError] = useState<string | null>(null)
  const [pluginsApproved, setPluginsApproved] = useState(false)
  const [steps, setSteps] = useState<ProgressStep[]>([])
  const [importing, setImporting] = useState(false)
  const [agent, setAgent] = useState<Agent | null>(null)
  /** The GitHub copy this wizard made that is not an agent yet (given back when left). */
  const pendingCopy = useRef<string | null>(null)
  const importingNow = useRef(false)

  /** Gives back the GitHub copy not imported; the app keeps it when an agent or plugin uses it. */
  function discardPendingCopy() {
    const folder = pendingCopy.current
    if (!folder) return
    pendingCopy.current = null
    // A copy that could not be removed now is removed at a later start of the app.
    discardGithubProject(folder).catch((discardError: unknown) => console.warn('could not remove the GitHub copy', discardError))
  }

  // Leaving the wizard gives the copy back, unless an import of it is still running.
  useEffect(
    () => () => {
      if (!importingNow.current) discardPendingCopy()
    },
    [],
  )

  /**
   * Step 1 → 2: read the project folder (chosen, or the GitHub copy).
   *
   * @returns Whether Check could read it
   */
  async function readNewProject(folder: string, origin: GithubOrigin | null): Promise<boolean> {
    setSourceBusy('reading')
    setSourceFailure(null)
    try {
      const read = await inspectProjectFolder(folder)
      setSummary(read)
      setGithubOrigin(origin)
      setPluginsApproved(false)
      setCheckError(null)
      setStage('check')
      return true
    } catch (readError) {
      setSourceFailure({ title: t.readFailedTitle, hint: describeError(readError) })
      return false
    } finally {
      setSourceBusy(null)
    }
  }

  /** In step 2: read the same folder again (another main workflow, a credential file used). */
  async function reread(main?: string | null) {
    if (!summary) return
    setRereading(true)
    setCheckError(null)
    try {
      setSummary(await inspectProjectFolder(summary.folder, main))
    } catch (readError) {
      setCheckError(describeError(readError))
    } finally {
      setRereading(false)
    }
  }

  async function chooseFolder() {
    setSourceFailure(null)
    let folder: string | null
    try {
      folder = await pickProjectFolder(t.pickerTitle)
    } catch (pickError) {
      setSourceFailure({ title: t.readFailedTitle, hint: describeError(pickError) })
      return
    }
    if (folder) await readNewProject(folder, null)
  }

  async function cloneFromGithub() {
    const parsed = parseGithubRepository(githubFields.repository)
    setSourceFailure(null)
    setCloningRepository(parsed ? `${parsed.owner}/${parsed.repo}` : githubFields.repository.trim())
    setSourceBusy('cloning')
    discardPendingCopy()
    try {
      const outcome = await cloneGithubProject(githubFields.repository, githubFields.branch, githubFields.subfolder)
      if (outcome.status === 'failed') {
        const failure = t.githubFailures[outcome.reason]
        setSourceFailure({ title: failure.title, hint: failure.hint, detail: outcome.detail })
        setSourceBusy(null)
        return
      }
      pendingCopy.current = outcome.folder
      const read = await readNewProject(outcome.folder, { repository: outcome.repository, branch: outcome.branch })
      if (!read) discardPendingCopy()
    } catch (cloneError) {
      setSourceFailure({ title: t.githubFailures.other.title, hint: t.githubFailures.other.hint, detail: describeError(cloneError) })
      setSourceBusy(null)
    } finally {
      setCloningRepository(null)
    }
  }

  function backToSource() {
    discardPendingCopy()
    setStage('folder')
    setSourceFailure(null)
    setSteps([])
    setAgent(null)
  }

  async function startImport() {
    const main = summary?.main
    if (!summary || !main) return
    setStage('import')
    setImporting(true)
    importingNow.current = true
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
      // The copy is the agent's project folder now.
      pendingCopy.current = null
      setAgent(made)
    } catch {
      // The failed step says why.
    } finally {
      importingNow.current = false
      setImporting(false)
    }
  }

  const ready = summary !== null && canImport(summary, pluginsApproved)
  const credentialsMissing = summary?.credentials.some((need) => !need.ready) ?? false
  return (
    <AppShell agents={{ kind: 'list' }}>
      <PageFrame>
        <PageTitleBlock title={t.title} subtitle={t.subtitle} />
        <Card className="flex w-full max-w-[920px] flex-col gap-6 p-6 sm:p-8">
          <ImportStepper stage={stage} />
          {!desktop && (
            <p className="m-0 flex items-center gap-2 rounded-xl border border-line bg-subtle p-3 text-[13px] text-ink-2">
              <Icon name="info" size={16} className="shrink-0" />
              {t.desktopOnly}
            </p>
          )}
          {stage === 'folder' && (
            <SourceStep
              kind={sourceKind}
              onKindChange={(kind) => {
                setSourceKind(kind)
                setSourceFailure(null)
              }}
              fields={githubFields}
              onFieldsChange={(fields) => {
                setGithubFields(fields)
                setSourceFailure(null)
              }}
              busy={sourceBusy}
              cloningRepository={cloningRepository}
              failure={sourceFailure}
              disabled={!desktop}
              onChooseFolder={() => void chooseFolder()}
              onCloneGithub={() => void cloneFromGithub()}
            />
          )}
          {stage === 'check' && summary && (
            <SummaryCard
              summary={summary}
              github={githubOrigin}
              pluginsApproved={pluginsApproved}
              onApprovePlugins={setPluginsApproved}
              onPickMain={(file) => void reread(file)}
              onRefresh={() => void reread(summary.main?.file)}
            >
              {checkError && <ImportNotice title={t.readFailedTitle} hint={checkError} />}
              <div className="flex flex-wrap items-center justify-between gap-2">
                <Button variant="secondary" onClick={backToSource} disabled={rereading}>
                  <Icon name="arrowLeft" size={16} />
                  {t.chooseAnotherFolder}
                </Button>
                <Button disabled={!ready || rereading} onClick={() => void startImport()}>
                  {rereading ? t.reading : t.importAction}
                  <Icon name="arrowRight" size={16} />
                </Button>
              </div>
            </SummaryCard>
          )}
          {stage === 'import' && summary && (
            <section className="flex w-full flex-col gap-5">
              <header className="flex flex-col gap-1">
                <h2 className="m-0 text-[18px] font-semibold">{githubOrigin ? githubOrigin.repository : summary.folderName}</h2>
                {importing && <span className="text-[13px] text-body">{t.importing}</span>}
              </header>
              <ProgressList steps={steps} />
              {agent && (
                <div role="status" className="flex items-start gap-3 rounded-xl border border-brand-line bg-brand-tint p-4">
                  <span aria-hidden="true" className="flex size-8 shrink-0 items-center justify-center rounded-full bg-teal text-ink">
                    <Icon name="check" size={16} strokeWidth={3} />
                  </span>
                  <div className="flex min-w-0 flex-col gap-2">
                    <span className="text-[16px] font-semibold">{t.doneTitle(agent.name)}</span>
                    <span className="text-body">{githubOrigin ? t.doneBodyGithub : t.doneBody}</span>
                    {credentialsMissing && <span className="text-ink-2">{t.credentialsStillMissing}</span>}
                    <div>
                      <LinkButton to={agentPath('testRun', agent.id)} className="!text-inverse">
                        {t.openTest}
                        <Icon name="arrowRight" size={16} />
                      </LinkButton>
                    </div>
                  </div>
                </div>
              )}
              {!agent && !importing && (
                <footer className="flex flex-wrap items-center justify-between gap-2 border-t border-line pt-5">
                  <Button variant="secondary" onClick={() => setStage('check')}>
                    <Icon name="arrowLeft" size={16} />
                    {t.back}
                  </Button>
                  <Button variant="ghost" onClick={backToSource}>
                    {t.chooseAnotherFolder}
                  </Button>
                </footer>
              )}
            </section>
          )}
        </Card>
      </PageFrame>
    </AppShell>
  )
}
