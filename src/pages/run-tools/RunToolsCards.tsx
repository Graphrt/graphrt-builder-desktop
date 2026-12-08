import { useCallback, useEffect, useState } from 'react'
import { getRunRecording } from '@/api/recordings'
import type { RunRecording } from '@/api/recordingTypes'
import { toError } from '@/lib/errors'
import { CheaperModelsCard } from './CheaperModelsCard'
import { RunFixCard } from './RunFixCard'
import { RunRecordingCard } from './RunRecordingCard'

interface RunToolsCardsProps {
  runId: string
  agentId: string
  /** Only a finished run has anything to offer. */
  status: 'done' | 'failed'
  /** What a failed run said. */
  failureMessage?: string
  className?: string
}

/**
 * What a person can do with a finished run on this computer, in the order they would want it:
 * its recording (play it again free, compare it), a cheaper model for the same job (a run that
 * worked and has a recording), and a fix (a run that failed).
 */
export function RunToolsCards({ runId, agentId, status, failureMessage, className }: RunToolsCardsProps) {
  const [recording, setRecording] = useState<RunRecording | null>(null)
  const [error, setError] = useState<Error | null>(null)

  const reload = useCallback(() => {
    getRunRecording(runId)
      .then((loaded) => {
        setRecording(loaded)
        setError(null)
      })
      .catch((loadError: unknown) => setError(toError(loadError)))
  }, [runId])

  useEffect(() => {
    setRecording(null)
    reload()
  }, [reload])

  return (
    <div className={className ?? 'flex flex-col gap-3'}>
      <RunRecordingCard runId={runId} agentId={agentId} recording={recording} error={error} onChanged={reload} />
      {recording?.saved && !recording.replayOf && status === 'done' && <CheaperModelsCard runId={runId} agentId={agentId} recording={recording} />}
      {recording && !recording.replayOf && status === 'failed' && <RunFixCard runId={runId} hasRecording={recording.saved} failureMessage={failureMessage} />}
    </div>
  )
}
