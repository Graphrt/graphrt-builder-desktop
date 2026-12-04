import { useEffect, useState } from 'react'
import { listAgentFiles, readAgentFile } from '@/api/projects'
import type { ProjectFile, ProjectFileGroup } from '@/api/projectTypes'
import { joinClassNames } from '@/components/ui'
import { messages } from '@/i18n'
import { describeError } from '@/lib/agentDisplay'

const codeClassNames = 'm-0 overflow-x-auto rounded-xl border border-line bg-surface p-4 font-mono text-[12px] leading-[1.6] text-ink-2'
const groupOrder: ProjectFileGroup[] = ['workflow', 'sql', 'rules', 'project']

/** A file's name for the list: its path without the folder it is grouped under. */
export function fileLabel(path: string): string {
  return path.includes('/') ? path.slice(path.indexOf('/') + 1) : path
}

/**
 * The Source tab. An agent that is one document shows its workflow document as stored. An agent
 * the builder made with files (long SQL, instructions for the model) shows its files: a list on
 * the left, the chosen file on the right, read only (changes go through the chat). The files are
 * those of the current version, loaded again when a new version is saved.
 */
export function SourceTabContent({ agentId, agentVersion, flowYaml }: { agentId: string; agentVersion: number; flowYaml: string }) {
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
  return <SourceFiles agentId={agentId} agentVersion={agentVersion} files={files} current={current} onChoose={setChosen} />
}

function SourceFiles({
  agentId,
  agentVersion,
  files,
  current,
  onChoose,
}: {
  agentId: string
  agentVersion: number
  files: ProjectFile[]
  current: ProjectFile
  onChoose: (path: string) => void
}) {
  const t = messages().builder.sourceFiles
  const [text, setText] = useState<string | null>(null)
  const [error, setError] = useState<string | null>(null)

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
        <div className="min-w-0 flex-1">
          <pre aria-label={current.path} className={codeClassNames}>
            {error ?? text ?? t.loading}
          </pre>
        </div>
      </div>
      <p className="m-0 text-[12px] text-muted">{t.readOnly}</p>
    </div>
  )
}
