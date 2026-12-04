import { useEffect, useState } from 'react'
import type { AgentProject, ProjectSummary } from '@/api/projectTypes'
import { getAgentProject, reloadAgentProject, setBuilderWrites } from '@/api/projects'
import { Button, Card } from '@/components/ui'
import { formatDateTime } from '@/i18n/format'
import { useT } from '@/i18n'
import { describeError } from '@/lib/agentDisplay'

/** Plugins of the project whose files changed since they were approved. */
export function changedPlugins(summary: ProjectSummary): string[] {
  return summary.plugins.filter((plugin) => plugin.used && !plugin.approved && plugin.problem === null).map((plugin) => plugin.name)
}

/**
 * The project folder of an imported agent, on its Steps tab, with "Reload from folder": the
 * folder is read again now (every run does it too) and, after the person approves, plugins
 * whose files changed are installed again. Shows nothing for other agents.
 */
export function AgentProjectCard({ agentId, onReloaded }: { agentId: string; onReloaded?: () => void }) {
  const t = useT().projects
  const [project, setProject] = useState<AgentProject | null>(null)
  const [busy, setBusy] = useState<false | 'reload' | 'approve'>(false)
  const [notice, setNotice] = useState<string | null>(null)
  const [changed, setChanged] = useState<string[]>([])
  const [error, setError] = useState<string | null>(null)

  useEffect(() => {
    let isCurrent = true
    getAgentProject(agentId)
      .then((loaded) => isCurrent && setProject(loaded))
      .catch(() => isCurrent && setProject(null))
    return () => {
      isCurrent = false
    }
  }, [agentId])

  if (!project) return null

  async function reload(approvePlugins: boolean) {
    setBusy(approvePlugins ? 'approve' : 'reload')
    setError(null)
    setNotice(null)
    try {
      const summary = await reloadAgentProject(agentId, approvePlugins)
      const stillChanged = changedPlugins(summary)
      setChanged(stillChanged)
      setNotice(summary.problems[0] ?? (stillChanged.length === 0 ? t.reloaded : null))
      setProject(await getAgentProject(agentId))
      onReloaded?.()
    } catch (reloadError) {
      setError(describeError(reloadError))
    } finally {
      setBusy(false)
    }
  }

  async function allowBuilder(allowed: boolean) {
    setError(null)
    try {
      setProject(await setBuilderWrites(agentId, allowed))
    } catch (writeError) {
      setError(describeError(writeError))
    }
  }

  return (
    <Card className="flex flex-col gap-2 p-4" aria-label={t.cardTitle}>
      <span className="font-semibold">{t.cardTitle}</span>
      <dl className="m-0 grid grid-cols-[max-content_1fr] gap-x-3 gap-y-1 text-[13px]">
        <dt className="text-muted">{t.cardFolder}</dt>
        <dd className="m-0 break-all">{project.folder}</dd>
        <dt className="text-muted">{t.cardMain}</dt>
        <dd className="m-0">{project.main}</dd>
      </dl>
      <span className="text-[12px] text-ink-2">{t.cardReadAt(formatDateTime(new Date(project.readAt)))}</span>
      {!project.folderExists && <span role="alert" className="text-[13px] text-danger">{t.cardFolderGone}</span>}
      {changed.length > 0 && <span className="text-[13px] text-ink-2">{t.pluginsChanged(changed.join(', '))}</span>}
      <label className="flex items-start gap-2 text-[13px]">
        <input
          type="checkbox"
          checked={project.builderMayWrite}
          onChange={(event) => void allowBuilder(event.target.checked)}
          className="mt-0.5 size-4 shrink-0 accent-ink"
        />
        <span>
          {t.builderMayWrite}
          <span className="block text-[12px] text-muted">{t.builderMayWriteHelp}</span>
        </span>
      </label>
      {notice && <span role="status" className="text-[13px] text-ink-2">{notice}</span>}
      {error && <span role="alert" className="text-[13px] text-danger">{error}</span>}
      <div className="flex flex-wrap gap-2">
        <Button variant="secondary" size="sm" disabled={busy !== false} onClick={() => void reload(false)}>
          {busy === 'reload' ? t.reloading : t.reload}
        </Button>
        {changed.length > 0 && (
          <Button size="sm" disabled={busy !== false} onClick={() => void reload(true)}>
            {busy === 'approve' ? t.approving : t.approveChanges}
          </Button>
        )}
      </div>
    </Card>
  )
}
