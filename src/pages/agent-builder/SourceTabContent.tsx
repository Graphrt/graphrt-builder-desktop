import { useEffect, useState } from 'react'
import { exportAgentProject, listAgentFiles, readAgentFile, saveProjectFile } from '@/api/projects'
import type { ProjectFile, ProjectFileGroup } from '@/api/projectTypes'
import { Button, joinClassNames } from '@/components/ui'
import { useCanChange } from '@/hooks/useCanChange'
import { GithubPushPanel } from './GithubPushPanel'
import { messages } from '@/i18n'
import { describeError } from '@/lib/agentDisplay'

const codeClassNames = 'm-0 overflow-x-auto rounded-xl border border-line bg-surface p-4 font-mono text-[12px] leading-[1.6] text-ink-2'
const groupOrder: ProjectFileGroup[] = ['workflow', 'sql', 'rules', 'project']

/** A file's name for the list: its path without the folder it is grouped under. */
export function fileLabel(path: string): string {
  return path.includes('/') ? path.slice(path.indexOf('/') + 1) : path
}

/**
 * The Source tab (see below). `onSaved` runs after a file was saved as a new version, so the page
 * reads the agent again.
 */
/**
 * The Source tab. An agent that is one document shows its workflow document as stored. An agent
 * the builder made with files (long SQL, instructions for the model) shows its files: a list on
 * the left, the chosen file on the right, read only (changes go through the chat). The files are
 * those of the current version, loaded again when a new version is saved.
 */
export function SourceTabContent({
  agentId,
  agentName,
  agentVersion,
  flowYaml,
  onSaved,
}: {
  agentId: string
  agentName: string
  agentVersion: number
  flowYaml: string
  onSaved?: () => void
}) {
  const { canChange } = useCanChange(agentId)
  const [files, setFiles] = useState<ProjectFile[]>([])
  const [chosen, setChosen] = useState<string | null>(null)

  useEffect(() => {
    let isCurrent = true
    listAgentFiles(agentId)
      .then((listed) => isCurrent && setFiles(listed))
      .catch(() => isCurrent && setFiles([]))
    return () => {
      isCurrent = false
    }
  }, [agentId, agentVersion])

  if (files.length === 0) return <pre className={codeClassNames}>{flowYaml}</pre>
  const current = files.find((file) => file.path === chosen) ?? files[0]
  return (
    <SourceFiles
      agentId={agentId}
      agentName={agentName}
      agentVersion={agentVersion}
      files={files}
      current={current}
      onChoose={setChosen}
      canChange={canChange}
      onSaved={onSaved}
    />
  )
}

function SourceFiles({
  agentId,
  agentName,
  agentVersion,
  files,
  current,
  onChoose,
  canChange,
  onSaved,
}: {
  agentId: string
  agentName: string
  agentVersion: number
  files: ProjectFile[]
  current: ProjectFile
  onChoose: (path: string) => void
  canChange: boolean
  onSaved?: () => void
}) {
  const t = messages().builder.sourceFiles
  const [pushing, setPushing] = useState(false)
  const [text, setText] = useState<string | null>(null)
  const [error, setError] = useState<string | null>(null)
  // The text being edited, or null when the file is only shown.
  const [draft, setDraft] = useState<string | null>(null)
  const [busy, setBusy] = useState<false | 'save' | 'export'>(false)
  const [problem, setProblem] = useState<string | null>(null)
  const [notice, setNotice] = useState<string | null>(null)

  useEffect(() => {
    setDraft(null)
    setProblem(null)
  }, [current.path, agentVersion])

  async function save() {
    if (draft === null) return
    setBusy('save')
    setProblem(null)
    try {
      const saved = await saveProjectFile(agentId, current.path, draft, current.hash, agentVersion)
      setDraft(null)
      setNotice(saved.note)
      onSaved?.()
    } catch (saveError) {
      setProblem(describeError(saveError))
    } finally {
      setBusy(false)
    }
  }

  async function exportProject() {
    setBusy('export')
    setProblem(null)
    setNotice(null)
    try {
      const written = await exportAgentProject(agentId, agentName, t.exportTitle)
      if (written) setNotice(t.exported(written))
    } catch (exportError) {
      setProblem(describeError(exportError))
    } finally {
      setBusy(false)
    }
  }

  useEffect(() => {
    let isCurrent = true
    setText(null)
    setError(null)
    readAgentFile(agentId, current.path)
      .then((loaded) => isCurrent && setText(loaded))
      .catch((readError: unknown) => isCurrent && setError(describeError(readError)))
    return () => {
      isCurrent = false
    }
  }, [agentId, agentVersion, current.path])

  return (
    <div className="flex flex-col gap-2">
      <div className="flex min-w-0 flex-wrap gap-3 sm:flex-nowrap">
        <nav aria-label={t.listLabel} className="flex w-full shrink-0 flex-col gap-3 sm:w-[210px]">
          {groupOrder.map((group) => {
            const inGroup = files.filter((file) => file.kind === group)
            if (inGroup.length === 0) return null
            return (
              <div key={group} className="flex flex-col gap-0.5">
                <span className="px-2 text-[11px] font-semibold uppercase tracking-wide text-muted">{t.groups[group]}</span>
                {inGroup.map((file) => (
                  <button
                    key={file.path}
                    type="button"
                    aria-current={file.path === current.path ? 'true' : undefined}
                    title={file.path}
                    onClick={() => onChoose(file.path)}
                    className={joinClassNames(
                      'truncate rounded-lg border-0 px-2 py-1 text-left font-mono text-[12px]',
                      file.path === current.path ? 'bg-selected text-ink' : 'bg-transparent text-ink-2 hover:bg-subtle',
                    )}
                  >
                    {fileLabel(file.path)}
                  </button>
                ))}
              </div>
            )
          })}
        </nav>
        <div className="flex min-w-0 flex-1 flex-col gap-2">
          {draft === null ? (
            <pre aria-label={current.path} className={codeClassNames}>
              {error ?? text ?? t.loading}
            </pre>
          ) : (
            <textarea
              aria-label={t.editLabel(current.path)}
              value={draft}
              onChange={(event) => setDraft(event.target.value)}
              spellCheck={false}
              className={joinClassNames(codeClassNames, 'min-h-[260px] w-full resize-y')}
            />
          )}
          {canChange && current.editable && text !== null && (
            <div className="flex flex-wrap gap-2">
              {draft === null ? (
                <Button variant="secondary" size="sm" onClick={() => setDraft(text)}>
                  {t.edit}
                </Button>
              ) : (
                <>
                  <Button size="sm" disabled={busy !== false || draft === text} onClick={() => void save()}>
                    {busy === 'save' ? t.saving : t.save}
                  </Button>
                  <Button variant="secondary" size="sm" disabled={busy !== false} onClick={() => setDraft(null)}>
                    {t.cancel}
                  </Button>
                </>
              )}
            </div>
          )}
        </div>
      </div>
      {problem && <span role="alert" className="text-[13px] text-danger">{problem}</span>}
      {notice && <span role="status" className="text-[13px] text-ink-2">{notice}</span>}
      <p className="m-0 text-[12px] text-muted">{t.readOnly}</p>
      {canChange && (
        <div className="flex flex-wrap items-center gap-3">
          <Button variant="secondary" size="sm" disabled={busy !== false} onClick={() => void exportProject()}>
            {busy === 'export' ? t.exporting : t.export}
          </Button>
          <Button variant="secondary" size="sm" disabled={busy !== false || pushing} onClick={() => setPushing(true)}>
            {messages().githubPush.button}
          </Button>
          <span className="text-[12px] text-muted">{t.exportWarning}</span>
        </div>
      )}
      {canChange && pushing && <GithubPushPanel agentId={agentId} agentName={agentName} onClose={() => setPushing(false)} />}
    </div>
  )
}
