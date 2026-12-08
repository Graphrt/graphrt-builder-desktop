import { useState } from 'react'
import { useNavigate } from 'react-router-dom'
import { applyRunFix, proposeRunFix, rejectRunFix } from '@/api/heal'
import type { HealReport } from '@/api/healTypes'
import { runAgainRecorded } from '@/api/recordings'
import { Button } from '@/components/ui'
import { toError } from '@/lib/errors'
import { runReviewPath } from '@/routes'
import { useT } from '@/i18n'

interface RunFixCardProps {
  runId: string
  hasRecording: boolean
  failureMessage?: string
}

type Proposal = Extract<HealReport, { status: 'proposal' }>

const cardClassNames = 'flex flex-col gap-3 rounded-xl border border-danger-line bg-surface p-4'

/** A unified diff with its added and removed lines in colour. */
export function DiffView({ diff, label }: { diff: string; label: string }) {
  return (
    <pre aria-label={label} className="m-0 max-h-[280px] overflow-auto rounded-lg border border-line bg-canvas p-3 font-mono text-[12px] leading-relaxed">
      {diff.split('\n').map((line, index) => {
        const tone = line.startsWith('+') && !line.startsWith('+++') ? 'text-ok-deep' : line.startsWith('-') && !line.startsWith('---') ? 'text-danger' : 'text-ink-2'
        return (
          // The diff is read-only text and never reordered, so the line position is its identity.
          <span key={index} className={`block whitespace-pre-wrap ${tone}`}>
            {line || ' '}
          </span>
        )
      })}
    </pre>
  )
}

function ProposalView({ proposal, onDone }: { proposal: Proposal; onDone: (text: string, ok: boolean) => void }) {
  const t = useT().runTools.fix
  const [isSaving, setIsSaving] = useState(false)

  const approve = async () => {
    setIsSaving(true)
    try {
      await applyRunFix(proposal.proposalId)
      onDone(t.approved, true)
    } catch (applyError) {
      onDone(t.couldNotApply(toError(applyError).message), false)
    }
  }
  const refuse = async () => {
    setIsSaving(true)
    try {
      await rejectRunFix(proposal.proposalId)
      onDone(t.refused, true)
    } catch (refuseError) {
      onDone(t.couldNotApply(toError(refuseError).message), false)
    }
  }

  return (
    <div className="flex flex-col gap-3">
      <h4 className="m-0 text-[14px] font-semibold">{t.proposalHeading}</h4>
      <p className="m-0 leading-normal">{proposal.explanation}</p>
      <p className="m-0 text-[13px] text-muted">{t.cause(proposal.cause)}</p>
      <div className="flex flex-col gap-1.5">
        <span className="text-[13px] font-medium">{t.changes}</span>
        <DiffView diff={proposal.diff} label={t.changes} />
      </div>
      <div className="flex flex-col gap-1">
        <span className="text-[13px] font-medium">{t.provedHeading}</span>
        <ul className="m-0 flex list-none flex-col gap-0.5 p-0 text-[13px] text-ok-deep">
          {proposal.provedAgainst.map((proved) => (
            <li key={proved.runId}>✓ {proved.isTheFailedRun ? t.provedFailed : t.provedEarlier}</li>
          ))}
        </ul>
      </div>
      <div className="flex flex-wrap gap-2">
        <Button variant="approve" onClick={() => void approve()} disabled={isSaving}>
          {isSaving ? t.approving : t.approve}
        </Button>
        <Button variant="secondary" onClick={() => void refuse()} disabled={isSaving}>
          {t.refuse}
        </Button>
      </div>
    </div>
  )
}

function Answer({ report }: { report: Exclude<HealReport, { status: 'proposal' }> }) {
  const t = useT().runTools.fix
  const text =
    report.status === 'nothingToMend'
      ? t.nothingToMend
      : report.status === 'cannotReplay'
        ? t.cannotReplay(report.detail)
        : report.status === 'notMendable'
          ? t.notMendable(report.why.replace(/\.$/, ''))
          : t.gaveUp(report.tried)
  return (
    <p role="status" className="m-0 leading-normal text-body">
      {text}
    </p>
  )
}

/**
 * A run that failed: Graphrt looks for a small change to the agent, proves it against the failed
 * run's recording and earlier good runs, and shows it as a diff with the buttons to approve or
 * refuse. Without a recording it offers to run the agent again with one first.
 */
export function RunFixCard({ runId, hasRecording, failureMessage }: RunFixCardProps) {
  const t = useT().runTools.fix
  const runAgainLabel = useT().runTools.recording.runAgainRecorded
  const navigate = useNavigate()
  const [report, setReport] = useState<HealReport | null>(null)
  const [isLooking, setIsLooking] = useState(false)
  const [error, setError] = useState<Error | null>(null)
  const [outcome, setOutcome] = useState<{ ok: boolean; text: string } | null>(null)

  const look = async () => {
    setIsLooking(true)
    setError(null)
    try {
      setReport(await proposeRunFix(runId))
    } catch (lookError) {
      setError(toError(lookError))
    } finally {
      setIsLooking(false)
    }
  }

  const runAgain = async () => {
    setIsLooking(true)
    setError(null)
    try {
      const started = await runAgainRecorded(runId)
      navigate(runReviewPath(started.id))
    } catch (startError) {
      setError(toError(startError))
      setIsLooking(false)
    }
  }

  return (
    <section aria-labelledby={`fix-${runId}`} className={cardClassNames}>
      <h3 id={`fix-${runId}`} className="m-0 text-[15px] font-semibold">
        {t.heading}
      </h3>
      {failureMessage && <p className="m-0 break-words leading-normal text-body">{failureMessage}</p>}
      {!report && !outcome && (
        <>
          <p className="m-0 leading-normal text-body">{hasRecording ? t.intro : t.needsRecording}</p>
          <div>
            {hasRecording ? (
              <Button variant="primary" onClick={() => void look()} disabled={isLooking}>
                {isLooking ? t.looking : t.look}
              </Button>
            ) : (
              <Button variant="secondary" onClick={() => void runAgain()} disabled={isLooking}>
                {runAgainLabel}
              </Button>
            )}
          </div>
        </>
      )}
      {report?.status === 'proposal' && !outcome && <ProposalView proposal={report} onDone={(text, ok) => setOutcome({ ok, text })} />}
      {report && report.status !== 'proposal' && <Answer report={report} />}
      {outcome && (
        <p role={outcome.ok ? 'status' : 'alert'} className={`m-0 ${outcome.ok ? 'text-ok-deep' : 'text-danger'}`}>
          {outcome.text}
        </p>
      )}
      {error && (
        <p role="alert" className="m-0 text-[13px] text-danger">
          {t.couldNot(error.message)}
        </p>
      )}
    </section>
  )
}
