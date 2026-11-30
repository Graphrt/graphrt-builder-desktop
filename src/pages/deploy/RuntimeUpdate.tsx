import { useState } from 'react'
import { planRuntimeUpdate, updateAgentRuntime } from '@/api/deploy'
import type { DeploymentView, RuntimeState, RuntimeUpdateOutcome, RuntimeUpdatePlan, UpgradeNotice } from '@/api/deployTypes'
import { Button } from '@/components/ui'
import { plainErrorMessage } from './deployDisplay'
import { messages } from '@/i18n'

/** `telegram-bot/send_message` as people read it: `send_message (telegram-bot)`. */
function toolName(reference: string): string {
  const [plugin, tool] = reference.split('/', 2)
  return tool ? `${tool} (${plugin})` : reference
}

/** The graphrt the online copy runs, for Connection details. */
export function describeRuntime(runtime: RuntimeState, runtimeVersion: string | null | undefined): string {
  switch (runtime.kind) {
    case 'current':
      return messages().deploy.runtime.runsGraphrt(runtime.version)
    case 'older':
      return messages().deploy.runtime.runsGraphrt(runtime.online)
    case 'own_image':
      return messages().deploy.runtime.runsOwnImage(runtime.image)
    case 'unknown':
      return messages().deploy.runtime.runsUnknown
    case 'no_tools':
      return runtimeVersion ? messages().deploy.runtime.runsGraphrt(runtimeVersion) : messages().deploy.runtime.runsUnknown
  }
}

function Notice({ notice }: { notice: UpgradeNotice }) {
  const text = messages().deploy.runtime
  if (notice.kind === 'tools_will_ask') {
    return (
      <li className="flex flex-col gap-1">
        <span>{text.toolsWillAsk(notice.since)}</span>
        <ul className="m-0 flex list-disc flex-col gap-0.5 pl-5">
          {notice.tools.map((tool) => (
            <li key={tool}>
              <code>{toolName(tool)}</code>
            </li>
          ))}
        </ul>
        <span className="text-muted">{text.toolsWillAskFix}</span>
      </li>
    )
  }
  return <li>{text.signedPausedRuns(notice.since)}</li>
}

function OutcomeMessage({ outcome }: { outcome: RuntimeUpdateOutcome }) {
  const text = messages().deploy.runtime
  if (outcome.kind === 'updated') {
    return (
      <p role="status" className="m-0 text-[13px] text-ok-deep">
        {text.updated(outcome.to)}
      </p>
    )
  }
  const sentence = outcome.kind === 'kept_old' ? text.keptOld : outcome.kind === 'rolled_back' ? text.rolledBack : text.rollBackFailed
  return (
    <div role="alert" className={`flex flex-col gap-1 text-[13px] ${outcome.kind === 'roll_back_failed' ? 'text-danger' : 'text-amber-deep'}`}>
      <span>{sentence}</span>
      <details>
        <summary className="cursor-pointer text-muted">{text.details}</summary>
        <span className="break-words text-body">{outcome.message}</span>
      </details>
    </div>
  )
}

interface RuntimeUpdateProps {
  agentId: string
  view: DeploymentView
  onViewChange: (view: DeploymentView) => void
  /** Another action of the online copy runs. */
  disabled: boolean
}

/**
 * The small "a newer graphrt is available" row of an online agent with its Update button: says
 * first what changes for the agent (plan), then updates and says how it ended.
 */
export function RuntimeUpdate({ agentId, view, onViewChange, disabled }: RuntimeUpdateProps) {
  const [plan, setPlan] = useState<RuntimeUpdatePlan | null>(null)
  const [phase, setPhase] = useState<'idle' | 'checking' | 'updating'>('idle')
  const [outcome, setOutcome] = useState<RuntimeUpdateOutcome | null>(null)
  const [errorMessage, setErrorMessage] = useState<string | null>(null)
  const text = messages().deploy.runtime
  const runtime = view.runtime
  const offered = runtime.kind === 'older' || runtime.kind === 'unknown'
  if (!offered && !outcome) return null

  async function check() {
    setPhase('checking')
    setErrorMessage(null)
    setOutcome(null)
    try {
      setPlan(await planRuntimeUpdate(agentId))
    } catch (error) {
      setErrorMessage(plainErrorMessage(error))
    } finally {
      setPhase('idle')
    }
  }

  async function update() {
    setPhase('updating')
    setErrorMessage(null)
    try {
      const result = await updateAgentRuntime(agentId)
      setOutcome(result.outcome)
      setPlan(null)
      onViewChange(result.view)
    } catch (error) {
      setErrorMessage(plainErrorMessage(error))
    } finally {
      setPhase('idle')
    }
  }

  const title = runtime.kind === 'older' ? text.olderTitle(runtime.online, runtime.available) : runtime.kind === 'unknown' ? text.unknownTitle(runtime.available) : null
  const available = runtime.kind === 'older' || runtime.kind === 'unknown' ? runtime.available : ''
  return (
    <div aria-label={text.update} className="flex flex-col gap-2 rounded-[10px] border border-line bg-subtle px-3 py-2.5 text-[13px]">
      {offered && title && (
        <div className="flex flex-wrap items-center justify-between gap-2">
          <span className="flex flex-col gap-0.5">
            <span className="font-medium text-ink">{title}</span>
            <span className="text-muted">{text.olderHint}</span>
          </span>
          {!plan && (
            <Button size="sm" variant="secondary" onClick={() => void check()} disabled={disabled || phase !== 'idle'}>
              {phase === 'checking' ? text.checking : text.update}
            </Button>
          )}
        </div>
      )}
      {plan && (
        <div role="dialog" aria-label={text.confirmTitle(available)} className="flex flex-col gap-2 rounded-lg border border-amber-line bg-amber-tint p-3">
          <span className="font-semibold text-amber-deep">{text.confirmTitle(available)}</span>
          {plan.notices.length === 0 ? (
            <span className="text-body">{text.nothingChanges}</span>
          ) : (
            <ul className="m-0 flex list-none flex-col gap-2 p-0 text-body">
              {plan.notices.map((notice) => (
                <Notice key={notice.kind} notice={notice} />
              ))}
            </ul>
          )}
          {plan.madeAgain && <span className="text-body">{text.madeAgain}</span>}
          <span className="text-muted">{text.safety}</span>
          <div className="flex flex-wrap gap-2">
            <Button size="sm" onClick={() => void update()} disabled={disabled || phase !== 'idle'}>
              {phase === 'updating' ? text.updating : text.updateNow}
            </Button>
            <Button size="sm" variant="secondary" onClick={() => setPlan(null)} disabled={phase === 'updating'}>
              {text.notNow}
            </Button>
          </div>
        </div>
      )}
      {outcome && <OutcomeMessage outcome={outcome} />}
      {errorMessage && (
        <p role="alert" className="m-0 text-danger">
          {errorMessage}
        </p>
      )}
    </div>
  )
}
