import { useEffect, useState } from 'react'
import { useNavigate } from 'react-router-dom'
import { compareRunRecordings, deleteRunRecording, listRecordedRuns, replayRun, runAgainRecorded } from '@/api/recordings'
import type { RecordedRun, RecordingComparison, RunRecording } from '@/api/recordingTypes'
import { ConfirmChangeDialog } from '@/components/ConfirmChangeDialog'
import { Button, Select } from '@/components/ui'
import { toError } from '@/lib/errors'
import { runReviewPath } from '@/routes'
import { useLocale, useT } from '@/i18n'
import { RecordingComparisonView } from './RecordingComparisonView'
import { describeRecordedRun } from './runToolsDisplay'

interface RunRecordingCardProps {
  runId: string
  agentId: string
  recording: RunRecording | null
  error: Error | null
  /** The recording changed (kept or deleted): read it again. */
  onChanged: () => void
}

const cardClassNames = 'flex flex-col gap-3 rounded-xl border border-line bg-surface p-4'

/** Compare this run with another recorded run of the same agent. */
function CompareWithAnother({ runId, agentId }: { runId: string; agentId: string }) {
  const t = useT().runTools.recording
  const locale = useLocale()
  const [others, setOthers] = useState<RecordedRun[] | null>(null)
  const [otherId, setOtherId] = useState('')
  const [comparison, setComparison] = useState<RecordingComparison | null>(null)
  const [isComparing, setIsComparing] = useState(false)
  const [error, setError] = useState<Error | null>(null)

  useEffect(() => {
    let isCurrent = true
    listRecordedRuns(agentId)
      .then((runs) => isCurrent && setOthers(runs.filter((run) => run.runId !== runId)))
      .catch((loadError: unknown) => isCurrent && setError(toError(loadError)))
    return () => {
      isCurrent = false
    }
  }, [agentId, runId])

  const compare = async () => {
    setIsComparing(true)
    setError(null)
    try {
      setComparison(await compareRunRecordings(runId, otherId))
    } catch (compareError) {
      setError(toError(compareError))
    } finally {
      setIsComparing(false)
    }
  }

  if (others === null && !error) return null
  return (
    <div className="flex flex-col gap-2 border-t border-line pt-3">
      <span className="font-semibold">{t.compareHeading}</span>
      {others && others.length === 0 ? (
        <span className="text-[13px] text-body">{t.noOtherRuns}</span>
      ) : (
        <div className="flex flex-wrap items-end gap-2">
          <label className="flex min-w-[240px] flex-1 flex-col gap-1 text-[13px] text-body">
            {t.compareWith}
            <Select
              value={otherId}
              onChange={(value) => {
                setOtherId(value)
                setComparison(null)
              }}
              placeholder={t.chooseARun}
              options={(others ?? []).map((run) => ({ value: run.runId, label: t.runOf(describeRecordedRun(run, locale)) }))}
              className="h-10 w-full"
            />
          </label>
          <Button variant="secondary" onClick={() => void compare()} disabled={!otherId || isComparing}>
            {isComparing ? t.comparing : t.compare}
          </Button>
        </div>
      )}
      {error && (
        <p role="alert" className="m-0 text-[13px] text-danger">
          {t.couldNotStart(error.message)}
        </p>
      )}
      {comparison && <RecordingComparisonView comparison={comparison} />}
    </div>
  )
}

/**
 * Screen part "Recording of this run": whether the run was kept as a recording, playing it again
 * with no model call (a new run), comparing it with another recorded run, and deleting it.
 * A run without a recording offers to run again with one.
 */
export function RunRecordingCard({ runId, agentId, recording, error, onChanged }: RunRecordingCardProps) {
  const t = useT().runTools.recording
  const navigate = useNavigate()
  const [isStarting, setIsStarting] = useState(false)
  const [startError, setStartError] = useState<Error | null>(null)
  const [isConfirmingDelete, setIsConfirmingDelete] = useState(false)

  const start = async (begin: (runId: string) => Promise<{ id: string }>) => {
    setIsStarting(true)
    setStartError(null)
    try {
      const started = await begin(runId)
      navigate(runReviewPath(started.id))
    } catch (beginError) {
      setStartError(toError(beginError))
      setIsStarting(false)
    }
  }

  const remove = async () => {
    setIsConfirmingDelete(false)
    try {
      await deleteRunRecording(runId)
      onChanged()
    } catch (deleteError) {
      setStartError(toError(deleteError))
    }
  }

  return (
    <section aria-labelledby={`recording-${runId}`} className={cardClassNames}>
      <h3 id={`recording-${runId}`} className="m-0 text-[15px] font-semibold">
        {t.heading}
      </h3>
      {error && (
        <p role="alert" className="m-0 text-[13px] text-danger">
          {t.couldNotLoad(error.message)}
        </p>
      )}
      {!recording && !error && <span className="text-[13px] text-body">{t.loading}</span>}
      {recording?.replayOf && <p className="m-0 leading-normal text-body">{t.isReplay}</p>}
      {recording && !recording.replayOf && recording.saved && (
        <>
          <p className="m-0 leading-normal text-body">{t.saved(recording.modelCalls, recording.toolCalls + recording.stepCalls)}</p>
          <div className="flex flex-wrap gap-2">
            <Button variant="primary" onClick={() => void start(replayRun)} disabled={isStarting}>
              {isStarting ? t.playingAgain : t.playAgain}
            </Button>
            <Button variant="ghost" onClick={() => setIsConfirmingDelete(true)} disabled={isStarting}>
              {t.deleteRecording}
            </Button>
          </div>
          <CompareWithAnother runId={runId} agentId={agentId} />
        </>
      )}
      {recording && !recording.replayOf && !recording.saved && (
        <>
          <p className="m-0 leading-normal text-body">{t.notSaved}</p>
          <div className="flex flex-wrap items-center gap-3">
            <Button variant="secondary" onClick={() => void start(runAgainRecorded)} disabled={isStarting}>
              {isStarting ? t.playingAgain : t.runAgainRecorded}
            </Button>
            <span className="text-[13px] text-muted">{t.runAgainHint}</span>
          </div>
        </>
      )}
      {startError && (
        <p role="alert" className="m-0 text-[13px] text-danger">
          {t.couldNotStart(startError.message)}
        </p>
      )}
      {isConfirmingDelete && (
        <ConfirmChangeDialog title={t.deleteTitle} confirmLabel={t.deleteRecording} cancelLabel={t.cancel} onConfirm={() => void remove()} onCancel={() => setIsConfirmingDelete(false)}>
          <p className="m-0">{t.deleteBody}</p>
        </ConfirmChangeDialog>
      )}
    </section>
  )
}
