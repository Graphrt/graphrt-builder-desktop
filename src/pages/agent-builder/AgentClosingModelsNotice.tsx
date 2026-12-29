import { useState } from 'react'
import { Link } from 'react-router-dom'
import { isBackendErrorWithCode } from '@/api/client'
import { listClosingModels, replaceClosingModels, type ClosingModel, type ClosingStep, type SettingChange } from '@/api/modelLifecycle'
import { getAgentQuality } from '@/api/quality'
import type { Agent } from '@/api/types'
import { ConfirmChangeDialog } from '@/components/ConfirmChangeDialog'
import { ClosingModelPrices, ClosingNoticeBox } from '@/components/models/ClosingModelNotices'
import { Button, LinkButton } from '@/components/ui'
import { getHost } from '@/host'
import { useAsyncData } from '@/hooks/useAsyncData'
import { useCanChange } from '@/hooks/useCanChange'
import { messages } from '@/i18n'
import { describeError } from '@/lib/agentDisplay'
import { formatClosingDay, vendorName } from '@/lib/errorHelp'
import { agentPath } from '@/routes'

function describeSteps(steps: ClosingStep[]): string {
  const t = messages().modelClosing
  return steps
    .map((step) => {
      const name = step.title ?? step.id
      const place = t.places[step.place]
      return place ? t.stepWithPlace(name, place) : name
    })
    .join(', ')
}

/** Which model, in which steps, closing or closed when, and what that does in each place it is named. */
export function describeClosingLine(model: ClosingModel): string {
  const t = messages().modelClosing
  const vendor = vendorName(model.provider)
  const day = formatClosingDay(model.closes)
  const steps = describeSteps(model.steps)
  if (model.answeredBy && model.closed) return t.agentLineAnswered(model.model, vendor, day, steps, model.answeredBy)
  const line = model.closed ? t.agentLineClosed(model.model, vendor, day, steps) : t.agentLineCloses(model.model, vendor, day, steps)
  // A closed backup, memory or summary model does not stop a step the way its own model does: each says what it does.
  const places = [...new Set(model.steps.map((step) => step.place))]
  const effects = t.effects[model.closed ? 'after' : 'before']
  return [line, ...places.map((place) => effects[place]).filter(Boolean)].join(' ')
}

/** A setting change of the switch in plain words. */
export function describeSettingChange(change: SettingChange): string {
  const t = messages().modelClosing
  const name = change.stepTitle ?? change.stepId
  const place = t.places[change.place]
  const step = place && change.place !== 'backup' ? t.stepWithPlace(name, place) : name
  if (change.place === 'backup') return getHost().kind === 'web' ? t.backupChangeWeb(step, change.model) : t.backupChange(step, change.model)
  const fix = change.fix
  switch (fix.fix) {
    case 'removeSampling':
      return t.changeSampling(step, change.model, fix.setting)
    case 'removeThinkingBudget':
      return t.changeThinking(step, change.model)
    case 'removeThinkingOff':
      return t.changeThinkingOff(step, change.model)
    case 'noForcedTool':
      return t.changeForcedTool(step, change.model)
    case 'setEffort':
      if (fix.to !== 'none') return t.changeEffort(step, change.model, fix.from ?? '', fix.to)
      return fix.tools ? t.changeEffortNone(step, change.model) : t.changeEffortNoneSampling(step, change.model)
    case 'removeEffort':
      return t.changeEffortRemoved(step, change.model, fix.from)
    case 'endsWithAssistant':
      return t.keptForPrefill(step, change.model)
    case 'thinkingCountsInMaxTokens':
      return t.thinkingInLimit(step, change.model, fix.max_tokens)
  }
}

/**
 * The switch's changes, one line each: a backup is named once per step, and a level left out because reasoning is
 * set to none for the same model is said by that line alone.
 */
export function describeSettingChanges(changes: SettingChange[]): string[] {
  const noneFor = (change: SettingChange) =>
    changes.some((other) => other.stepId === change.stepId && other.model === change.model && other.place === change.place && other.fix.fix === 'setEffort' && other.fix.to === 'none')
  const kept = changes.filter((change) => !(change.fix.fix === 'removeEffort' && noneFor(change)))
  return [...new Set(kept.map(describeSettingChange))]
}

interface AgentClosingModelsNoticeProps {
  agent: Agent
  /** The agent runs online too: its online copy needs an update after the switch. */
  isOnline: boolean
  /** The online copy runs another release than the one in use (Update with latest changes puts it online). */
  onlineHasChanges?: boolean
  /** After the switch saved a new version: reload the agent, its steps and the chat. */
  onSwitched?: () => void
}

/** For an online agent: release the new version first when it is not the release in use, then update online. */
function OnlineNext({ agent, onlineHasChanges, isSwitched }: { agent: Agent; onlineHasChanges: boolean; isSwitched: boolean }) {
  const t = messages().modelClosing
  const qualityState = useAsyncData(() => getAgentQuality(agent.id), [agent.id, agent.currentVersion])
  const released = qualityState.data?.inUse?.agentVersion === agent.currentVersion
  if (!released) {
    return (
      <>
        <span className="leading-normal text-body">{isSwitched ? t.onlineReleaseFirst : t.online}</span>
        {isSwitched && (
          <LinkButton to={agentPath('agentReleases', agent.id)} size="sm" variant="secondary">
            {messages().quality.headerLink}
          </LinkButton>
        )}
      </>
    )
  }
  return (
    <>
      <span className="leading-normal text-body">{isSwitched ? t.onlineAfterSwitch : t.online}</span>
      {isSwitched && onlineHasChanges && (
        <LinkButton to={agentPath('putOnline', agent.id, { screen: 'review' })} size="sm" variant="secondary">
          {getHost().kind === 'web' ? messages().studio.publish.update : messages().deploy.updateWithLatestChanges}
        </LinkButton>
      )}
    </>
  )
}

/**
 * The agent uses a model its vendor shut down or will shut down soon, in any step or any place a step names one
 * (backups, memory, summaries): which model, when, what that does there, the suggested replacement and both
 * prices, and one switch for all of them as a new version (asked first: the new model can cost more, and the
 * dialog says which settings the new models refuse and are changed). A workflow of an imported project is named,
 * because the switch cannot write project files. An online agent is led through releasing the new version and
 * updating the online copy. Nothing when the agent uses no such model.
 */
export function AgentClosingModelsNotice({ agent, isOnline, onlineHasChanges = false, onSwitched }: AgentClosingModelsNoticeProps) {
  const closingState = useAsyncData(() => listClosingModels(agent.id), [agent.id, agent.currentVersion])
  const { canChange, reason } = useCanChange(agent.id)
  const [isAsking, setIsAsking] = useState(false)
  const [isSwitching, setIsSwitching] = useState(false)
  const [switchError, setSwitchError] = useState<string | null>(null)
  const [hasSwitched, setHasSwitched] = useState(false)
  const t = messages().modelClosing
  const models = closingState.data?.models ?? []
  const projectWorkflows = closingState.data?.projectWorkflows ?? []
  const settingChanges = closingState.data?.settingChanges ?? []

  const projectLines = projectWorkflows.map((workflow) => (
    <span key={workflow.workflow} className="leading-normal text-body">
      {t.projectWorkflow(workflow.workflow, workflow.models.map((model) => model.model).join(', '))}
    </span>
  ))

  if (models.length === 0) {
    if (!hasSwitched && projectWorkflows.length === 0) return null
    return (
      <ClosingNoticeBox title={hasSwitched ? t.switched : t.agentTitleBefore}>
        {hasSwitched && (
          <Link to={agentPath('versionHistory', agent.id)} className="text-[13px] font-medium">
            {t.versionHistory}
          </Link>
        )}
        {projectLines}
        {hasSwitched && isOnline && <OnlineNext agent={agent} onlineHasChanges={onlineHasChanges} isSwitched />}
      </ClosingNoticeBox>
    )
  }

  async function switchAll() {
    setIsSwitching(true)
    setSwitchError(null)
    try {
      await replaceClosingModels(agent.id)
      setIsAsking(false)
      setHasSwitched(true)
      onSwitched?.()
      await closingState.reload()
    } catch (error) {
      // Shown inside the dialog, which stays open over the note.
      setSwitchError(isBackendErrorWithCode(error, 'builder_busy') ? messages().abilities.section.builderBusy : t.couldNotSwitch(describeError(error)))
    } finally {
      setIsSwitching(false)
    }
  }

  const anyClosed = models.some((model) => model.closed)
  const changes = describeSettingChanges(settingChanges)
  return (
    <ClosingNoticeBox title={anyClosed ? t.agentTitleAfter : t.agentTitleBefore}>
      <ul className="m-0 flex list-none flex-col gap-3 p-0">
        {models.map((model) => (
          <li key={`${model.provider}/${model.model}`} className="flex flex-col gap-1">
            <span className="leading-normal text-body">
              {describeClosingLine(model)} {t.agentSuggested(model.replacement)}
            </span>
            <ClosingModelPrices closing={model} />
          </li>
        ))}
      </ul>
      {projectLines}
      {isOnline && <OnlineNext agent={agent} onlineHasChanges={onlineHasChanges} isSwitched={false} />}
      <Button size="sm" variant="primary" onClick={() => { setSwitchError(null); setIsAsking(true) }} disabled={!canChange || isSwitching} title={canChange ? undefined : (reason ?? undefined)}>
        {t.switchAll}
      </Button>
      {switchError && !isAsking && (
        <p role="alert" className="m-0 text-[13px] text-danger">
          {switchError}
        </p>
      )}
      {isAsking && (
        <ConfirmChangeDialog
          title={t.confirmTitle}
          confirmLabel={isSwitching ? t.switching : t.switchAll}
          cancelLabel={t.cancel}
          onConfirm={() => void switchAll()}
          onCancel={() => setIsAsking(false)}
          isBusy={isSwitching}
        >
          <p className="m-0">{t.confirmBody}</p>
          {models.map((model) => (
            <ClosingModelPrices key={`${model.provider}/${model.model}`} closing={model} />
          ))}
          {changes.length > 0 && (
            <div className="flex flex-col gap-1">
              <span className="font-medium">{t.changesTitle}</span>
              <ul className="m-0 flex list-disc flex-col gap-1 pl-5">
                {changes.map((change) => (
                  <li key={change}>{change}</li>
                ))}
              </ul>
            </div>
          )}
          {getHost().kind !== 'web' && <p className="m-0">{t.confirmSchedule}</p>}
          {isOnline && <p className="m-0">{t.onlineReleaseFirst}</p>}
          {switchError && (
            <p role="alert" className="m-0 text-[13px] text-danger">
              {switchError}
            </p>
          )}
        </ConfirmChangeDialog>
      )}
    </ClosingNoticeBox>
  )
}
