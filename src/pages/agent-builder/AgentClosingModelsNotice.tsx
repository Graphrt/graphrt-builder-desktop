import { useEffect, useRef, useState } from 'react'
import { Link } from 'react-router-dom'
import { isBackendErrorWithCode } from '@/api/client'
import { listClosingModels, replaceClosingModels, type AgentClosingModels, type ClosingModel, type ClosingStep, type SettingChange } from '@/api/modelLifecycle'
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

function stepNames(steps: ClosingStep[]): string {
  return [...new Set(steps.map((step) => step.title ?? step.id))].join(', ')
}

/**
 * Which model, closing or closed when, and one sentence per place it is named with the steps there: a closed
 * backup, memory or summary model does not stop a step the way its own model does.
 */
export function describeClosingLine(model: ClosingModel): string {
  const t = messages().modelClosing
  const vendor = vendorName(model.provider)
  const day = formatClosingDay(model.closes)
  if (model.answeredBy && model.closed) return t.agentLineAnswered(model.model, vendor, day, stepNames(model.steps), model.answeredBy)
  const line = model.closed ? t.agentLineClosed(model.model, vendor, day) : t.agentLineCloses(model.model, vendor, day)
  const effects = t.effects[model.closed ? 'after' : 'before']
  // A step that stops is not also one that goes on: it is named under its own model only.
  const stopping = new Set(model.steps.filter((step) => step.place === 'step').map((step) => step.id))
  const steps = model.steps.filter((step) => step.place === 'step' || step.place === 'backup' || !stopping.has(step.id))
  const places = [...new Set(steps.map((step) => step.place))]
  return [line, ...places.map((place) => effects[place]?.(stepNames(steps.filter((step) => step.place === place))))].filter(Boolean).join(' ')
}

/** One listed model: what happens where, the suggestion and both prices. */
function ClosingModelLine({ model }: { model: ClosingModel }) {
  return (
    <li className="flex flex-col gap-1">
      <span className="leading-normal text-body">
        {describeClosingLine(model)} {messages().modelClosing.agentSuggested(model.replacement)}
      </span>
      <ClosingModelPrices closing={model} />
    </li>
  )
}

/** What the person changes in an imported project's files themselves (the switch writes only the main workflow). */
export function projectSentences(closing: AgentClosingModels): string[] {
  const t = messages().modelClosing
  const project = closing.project
  if (!project) return []
  if (getHost().kind === 'web') return [t.projectCopy]
  const sentences: string[] = []
  const hasSwitch = closing.models.length > 0 && closing.canSwitch !== false
  if (hasSwitch) sentences.push(project.writesFolder ? t.projectWritten(project.mainFile) : t.projectKept(project.mainFile))
  // After the switch, or when the app could not write the folder: the main file still names the old model.
  else if (project.mainFileClosing && !project.configModel) sentences.push(t.projectMainClosing(project.mainFile))
  if (closing.projectWorkflows.length > 0) sentences.push(hasSwitch ? t.projectWorkflowFiles : t.projectWorkflowFilesNoSwitch)
  if (project.configModel) sentences.push(t.projectConfigModel(project.configModel))
  return sentences
}

function modelNames(models: ClosingModel[]): string {
  return models.map((model) => model.model).join(', ')
}

/** A setting change of the switch in plain words. */
export function describeSettingChange(change: SettingChange): string {
  const t = messages().modelClosing
  const name = change.stepTitle ?? change.stepId
  const place = t.places[change.place]
  const step = place && change.place !== 'backup' ? t.stepWithPlace(name, place) : name
  // Nothing on this computer rewrites a prompt that ends with an Assistant message, so that backup gets the plain text.
  if (change.place === 'backup' && change.fix.fix === 'backupThinks') return t.backupThinks(step, change.model)
  if (change.place === 'backup') return getHost().kind === 'web' || change.fix.fix === 'endsWithAssistant' ? t.backupChangeWeb(step, change.model) : t.backupChange(step, change.model)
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
    case 'turnThinkingOff':
      return fix.tools ? t.changeThinkingOffTools(step, change.model) : t.changeThinkingOffKept(step, change.model)
    case 'jsonSchemaAsJsonObject':
      return getHost().kind === 'web' ? t.changeJsonSchemaWeb(step, change.model) : t.changeJsonSchema(step, change.model)
    case 'backupThinks':
      return t.backupThinks(step, change.model)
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

/**
 * The closing models of the agent, read again for each version. While a newer version is read, the last answer
 * for this agent stays: the note must not vanish with its open question, or a click on its button, each time a
 * change in the chat saves a version. After a switch (`hasSwitched`) that answer is out of date, so it is not kept.
 */
function useClosingModels(agent: Agent, hasSwitched: boolean) {
  const { data, reload } = useAsyncData(
    async () => ({ agentId: agent.id, closing: await listClosingModels(agent.id) }),
    [agent.id, agent.currentVersion],
  )
  const lastAnswerRef = useRef(data)
  useEffect(() => {
    if (data) lastAnswerRef.current = data
  }, [data])
  const answer = data ?? (hasSwitched ? null : lastAnswerRef.current)
  return { closing: answer?.agentId === agent.id ? answer.closing : null, reload }
}

interface AgentClosingModelsNoticeProps {
  agent: Agent
  /** The agent runs online too: its online copy needs an update after the switch. */
  isOnline: boolean
  /** The online copy runs another release than the one in use (Update with latest changes puts it online). */
  onlineHasChanges?: boolean
  /** The agent version the online copy runs: its listed models keep the note up until it is moved too. */
  onlineVersion?: number | null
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
 * dialog says which settings the new models refuse and are changed). The workflows of an imported project and the
 * files to change there, and the helper agents on such a model, are named too. An online agent is led through
 * releasing the new version and updating the online copy, and the note stays while the version online still names
 * such a model. Nothing when none of them does.
 */
export function AgentClosingModelsNotice({ agent, isOnline, onlineHasChanges = false, onlineVersion = null, onSwitched }: AgentClosingModelsNoticeProps) {
  // The version online can still name a listed model after the current one was switched.
  const otherOnlineVersion = isOnline && onlineVersion !== null && onlineVersion !== agent.currentVersion ? onlineVersion : null
  const onlineState = useAsyncData(
    () => (otherOnlineVersion === null ? Promise.resolve(null) : listClosingModels(agent.id, otherOnlineVersion)),
    [agent.id, otherOnlineVersion],
  )
  const { canChange, reason } = useCanChange(agent.id)
  const [isAsking, setIsAsking] = useState(false)
  const [isSwitching, setIsSwitching] = useState(false)
  const [switchError, setSwitchError] = useState<string | null>(null)
  const [hasSwitched, setHasSwitched] = useState(false)
  const closingState = useClosingModels(agent, hasSwitched)
  const t = messages().modelClosing
  const closing: AgentClosingModels = closingState.closing ?? { models: [], settingChanges: [], projectWorkflows: [] }
  const { models, projectWorkflows } = closing
  const helpers = closing.helpers ?? []
  const onlineModels = onlineState.data?.models ?? []

  const extraLines = (
    <>
      {projectWorkflows.map((workflow) => (
        <div key={workflow.workflow} className="flex flex-col gap-1">
          <span className="font-medium">{t.projectWorkflow(workflow.workflow)}</span>
          <ul className="m-0 flex list-none flex-col gap-3 p-0">
            {workflow.models.map((model) => (
              <ClosingModelLine key={`${model.provider}/${model.model}`} model={model} />
            ))}
          </ul>
        </div>
      ))}
      {projectSentences(closing).map((sentence) => (
        <span key={sentence} className="leading-normal text-body">
          {sentence}
        </span>
      ))}
      {helpers.map((helper) => (
        <span key={helper.agentId} className="leading-normal text-body">
          <Link to={agentPath('builder', helper.agentId)} className="font-medium">
            {helper.name}
          </Link>{' '}
          {t.helperUses(modelNames(helper.models))}
        </span>
      ))}
      {helpers.length > 0 && isOnline && <span className="leading-normal text-body">{t.helperOnline}</span>}
      {otherOnlineVersion !== null && onlineModels.length > 0 && (
        <span className="leading-normal text-body">{t.onlineVersionUses(otherOnlineVersion, modelNames(onlineModels))}</span>
      )}
    </>
  )
  const everyModel = [...models, ...projectWorkflows.flatMap((workflow) => workflow.models), ...helpers.flatMap((helper) => helper.models), ...onlineModels]
  const answeredOnly = everyModel.length > 0 && everyModel.every((model) => model.closed && model.answeredBy === model.replacement)
  const title = answeredOnly ? t.agentTitleAnswered : everyModel.some((model) => model.closed && !model.answeredBy) ? t.agentTitleAfter : t.agentTitleBefore
  const mainFileClosing = Boolean(closing.project?.mainFileClosing)
  // Why a step stays on its model (its prompt ends with an Assistant message), in the note too.
  const keptLines = describeSettingChanges(closing.settingChanges.filter((change) => change.fix.fix === 'endsWithAssistant'))
  const switchedLine = hasSwitched && (
    <span className="leading-normal text-body">
      {t.switched}{' '}
      <Link to={agentPath('versionHistory', agent.id)} className="text-[13px] font-medium">
        {t.versionHistory}
      </Link>
    </span>
  )

  if (models.length === 0) {
    if (!hasSwitched && everyModel.length === 0 && !mainFileClosing) return null
    return (
      <ClosingNoticeBox title={everyModel.length === 0 && !mainFileClosing ? t.switched : title}>
        {everyModel.length > 0 || mainFileClosing ? switchedLine : null}
        {everyModel.length === 0 && hasSwitched && (
          <Link to={agentPath('versionHistory', agent.id)} className="text-[13px] font-medium">
            {t.versionHistory}
          </Link>
        )}
        {extraLines}
        {(hasSwitched || onlineModels.length > 0) && isOnline && <OnlineNext agent={agent} onlineHasChanges={onlineHasChanges} isSwitched />}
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

  const changes = describeSettingChanges(closing.settingChanges)
  // No model costs more after the switch: the dialog does not say it can.
  const samePrice = models.every(
    (model) =>
      model.answeredBy === model.replacement ||
      (model.price !== null && model.replacementPrice !== null && model.replacementPrice.input <= model.price.input && model.replacementPrice.output <= model.price.output),
  )
  return (
    <ClosingNoticeBox title={title}>
      {switchedLine}
      <ul className="m-0 flex list-none flex-col gap-3 p-0">
        {models.map((model) => (
          <ClosingModelLine key={`${model.provider}/${model.model}`} model={model} />
        ))}
      </ul>
      {keptLines.map((line) => (
        <span key={line} className="leading-normal text-body">
          {line}
        </span>
      ))}
      {extraLines}
      {isOnline && <OnlineNext agent={agent} onlineHasChanges={onlineHasChanges} isSwitched={hasSwitched} />}
      {closing.canSwitch !== false && (
        <Button size="sm" variant="primary" onClick={() => { setSwitchError(null); setIsAsking(true) }} disabled={!canChange || isSwitching} title={canChange ? undefined : (reason ?? undefined)}>
          {t.switchAll}
        </Button>
      )}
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
          <p className="m-0">{samePrice ? t.confirmBodySamePrice : t.confirmBody}</p>
          {models.map((model) => (
            <ClosingModelPrices key={`${model.provider}/${model.model}`} closing={model} />
          ))}
          {models
            .filter((model) => model.model.startsWith('ft:'))
            .map((model) => (
              <p key={model.model} className="m-0">
                {t.fineTunedLost(model.model, model.replacement)}
              </p>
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
          {projectSentences(closing).map((sentence) => (
            <p key={sentence} className="m-0">
              {sentence}
            </p>
          ))}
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
