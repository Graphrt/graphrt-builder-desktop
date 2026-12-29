import { useEffect, useId, useRef, useState, type FormEvent, type KeyboardEvent, type ReactNode } from 'react'
import { useNavigate, useSearchParams } from 'react-router-dom'
import { AppShell } from '@/components/layout'
import { Icon, joinClassNames } from '@/components/ui'
import {
  agentKindOptions,
  agentTemplates,
  findAgentTemplate,
  jobDescriptionPlaceholder,
  templatePromptText,
  type AgentKind,
  type AgentTemplate,
} from '@/pages/new-agent/agentTemplates'
import type { BuildRequestLocationState } from './agent-builder/buildRequestState'
import { ModelPickerChip } from './new-agent/ModelPickerChip'
import { FileDropTarget } from '@/components/fileDrop'
import { AttachedFilesList, AttachFilesButton } from './new-agent/AttachedFilesView'
import { attachFileDropAccept, fileFieldsOf, filesWaitingForRole, useAttachedFiles } from './new-agent/attachedFiles'
import { hostCan } from '@/host'
import { messages, useLocale } from '@/i18n'
import { createAgentFromPluginTemplate, listenToPluginEvents, listPluginTemplates } from '@/api/plugins'
import { useBackendSubscription } from '@/hooks/useBackendSubscription'
import { describeError } from '@/lib/agentDisplay'
import { agentPath, routePaths } from '@/routes'
import { useAsyncData } from '@/hooks/useAsyncData'
import { pluginTemplateCards } from './new-agent/pluginTemplates'
import { MissingPluginInstall } from './new-agent/MissingPluginInstall'
import { CreditBannerFromBalance } from '@/components/credit/CreditBannerFromBalance'
import { listBuildModes } from '@/api/builder'
import { BuildModePicker } from './new-agent/BuildModePicker'
import { DefaultModelClosingNotice } from '@/components/models/ClosingModelNotices'

/** Which kind of agent to make: Graphrt decides from the description unless the person picks one (inside "Advanced options"). */
type KindChoice = AgentKind | null

/** One-word key of a kind choice, for ids and the hint texts. */
type KindKey = AgentKind | 'automatic'

/** Width of a kind hint; it shrinks to the group on a narrower window. */
const kindHintWidthPx = 340

/**
 * Radio group for the kind of agent; the first choice (Graphrt decides) is the default.
 * Every choice has a short hint saying what that kind does and when to use it. The hint shows
 * while the pointer is over the choice, while the keyboard focus is on it, and after a tap
 * (a tap picks the choice); moving the pointer away, Escape or a press outside the group closes it. Each radio is
 * described by its hint (`aria-describedby`) for screen readers.
 * The hint looks like the other popups of the app (the list of `Select`): the surface colour with a thin border
 * and a soft shadow, so it is not a white box in the dark theme.
 */
function AgentKindPicker({ selectedKind, onSelect }: { selectedKind: KindChoice; onSelect: (kind: KindChoice) => void }) {
  const t = messages().newAgent
  const hintIdPrefix = useId()
  const groupRef = useRef<HTMLDivElement>(null)
  const [hoveredKey, setHoveredKey] = useState<KindKey | null>(null)
  const [focusedKey, setFocusedKey] = useState<KindKey | null>(null)
  const openKey = hoveredKey ?? focusedKey
  const [hintPlace, setHintPlace] = useState<{ left: number; top: number }>({ left: 0, top: 0 })

  /** Puts the hint right under its choice, pulled left when it would run out of the group (narrow windows, wrapped choices). */
  function placeHintUnder(choice: HTMLElement | null) {
    const group = groupRef.current
    if (!group || !choice) return
    const widestLeft = Math.max(0, group.clientWidth - Math.min(kindHintWidthPx, group.clientWidth))
    setHintPlace({ left: Math.min(choice.offsetLeft, widestLeft), top: choice.offsetTop + choice.offsetHeight + 8 })
  }
  const options: Array<{ value: KindChoice; key: KindKey; label: string }> = [
    { value: null, key: 'automatic', label: t.kindAutomatic },
    ...agentKindOptions.map((option) => ({ ...option, key: option.value })),
  ]

  // A touch screen has no "pointer left": a press anywhere outside the choices closes the hint.
  useEffect(() => {
    if (openKey === null) return
    function closeOnOutsidePress(event: PointerEvent) {
      if (groupRef.current && event.target instanceof Node && groupRef.current.contains(event.target)) return
      setHoveredKey(null)
      setFocusedKey(null)
    }
    document.addEventListener('pointerdown', closeOnOutsidePress)
    return () => document.removeEventListener('pointerdown', closeOnOutsidePress)
  }, [openKey])

  function closeOnEscape(event: KeyboardEvent<HTMLDivElement>) {
    if (event.key !== 'Escape' || openKey === null) return
    setHoveredKey(null)
    setFocusedKey(null)
  }

  return (
    <fieldset className="m-0 flex flex-col gap-2 border-0 p-0">
      <legend className="mb-1 p-0 text-[13px] font-semibold text-ink">{t.advancedKindTitle}</legend>
      <div ref={groupRef} onKeyDown={closeOnEscape} className="relative flex flex-wrap gap-2">
        {options.map((option) => {
          const isSelected = option.value === selectedKind
          return (
            <label
              key={option.key}
              onMouseEnter={(event) => {
                placeHintUnder(event.currentTarget)
                setHoveredKey(option.key)
              }}
              onMouseLeave={() => {
                // Leaving with the pointer also drops the hint a click left open, so it does not stay over the rows below.
                setHoveredKey((current) => (current === option.key ? null : current))
                setFocusedKey((current) => (current === option.key ? null : current))
              }}
              className={joinClassNames(
                'flex h-9 cursor-pointer items-center gap-2 rounded-full border bg-surface px-3.5 text-[13px]',
                isSelected ? 'border-ink font-semibold' : 'border-line-strong font-medium',
              )}
            >
              <input
                type="radio"
                name="kind"
                value={option.key}
                checked={isSelected}
                aria-describedby={`${hintIdPrefix}-${option.key}`}
                onChange={(event) => {
                  onSelect(option.value)
                  placeHintUnder(event.currentTarget.closest('label'))
                  setFocusedKey(option.key)
                }}
                onFocus={(event) => {
                  placeHintUnder(event.currentTarget.closest('label'))
                  setFocusedKey(option.key)
                }}
                onBlur={() => setFocusedKey((current) => (current === option.key ? null : current))}
                className="m-0 accent-ink"
              />
              {option.label}
            </label>
          )
        })}
        {options.map((option) => (
          <span
            key={option.key}
            id={`${hintIdPrefix}-${option.key}`}
            role="tooltip"
            hidden={openKey !== option.key}
            style={{ left: hintPlace.left, top: hintPlace.top, width: kindHintWidthPx }}
            className="pointer-events-none absolute z-10 box-border max-w-full rounded-[10px] border border-line-strong bg-surface px-3 py-2 text-[12px] font-normal leading-[1.5] text-ink-2 shadow-[0_8px_24px_rgba(0,0,0,0.14)]"
          >
            {t.kindHints[option.key]}
          </span>
        ))}
      </div>
    </fieldset>
  )
}

/**
 * The technical choices, closed by default: the kind of agent, where it runs and the model.
 * A business user never has to open it; the builder picks the kind from the description.
 */
function AdvancedOptions({ selectedKind, onSelectKind }: { selectedKind: KindChoice; onSelectKind: (kind: KindChoice) => void }) {
  const t = messages().newAgent
  return (
    <details className="group rounded-[12px] border border-line bg-surface px-4 py-2.5 text-[13px] text-body">
      <summary className="flex cursor-pointer list-none items-center gap-2 font-medium text-ink-2 marker:hidden [&::-webkit-details-marker]:hidden">
        <Icon name="settings" size={14} />
        {t.advancedOptions}
        <span className="font-normal text-muted">{t.advancedOptionsHint}</span>
      </summary>
      <div className="mt-3 flex flex-col gap-4 pb-1">
        <AgentKindPicker selectedKind={selectedKind} onSelect={onSelectKind} />
        <div className="flex flex-col gap-2">
          <span className="font-semibold text-ink">{t.advancedModelTitle}</span>
          <div className="flex flex-wrap items-center gap-2">
            <ModelPickerChip />
            <span className="flex h-[30px] items-center gap-1.5 rounded-lg bg-canvas px-2.5 text-[13px] text-ink-2">
              <Icon name="monitor" size={14} />
              {hostCan('backgroundRunner') ? t.runsOnThisComputer : t.runsOnTeamServer}
            </span>
          </div>
        </div>
      </div>
    </details>
  )
}

/** Small grey chip naming one plugin or connection a template needs. */
function TemplateNeedChip({ label }: { label: string }) {
  return (
    <span role="listitem" className="rounded-md bg-canvas px-2 py-0.5 text-[12px] font-medium text-ink-2">
      {label}
    </span>
  )
}

/**
 * A starter: picking it fills the prompt and the kind; it builds nothing by itself. The
 * exception is a card tagged "Ready to use" (an agent a plugin ships finished), which the
 * page makes at once. Every card has the same rows: title (and kind tag), what it does, what it needs (chips),
 * a short setup note, and the services/size line at the bottom.
 */
function TemplateCard({ template, isDisabled, onPick }: { template: AgentTemplate; isDisabled: boolean; onPick: (template: AgentTemplate) => void }) {
  const missingPlugins = template.missingPlugins ?? []
  // A card that waits for plugins is not a button (it holds the install buttons); it makes nothing until they are installed.
  if (missingPlugins.length > 0) {
    return (
      <article aria-label={template.title} className="flex h-full flex-col gap-2 rounded-[14px] border border-line bg-surface p-[18px] text-left text-ink">
        <TemplateCardBody template={template} footer={<MissingPluginInstall missingPlugins={missingPlugins} />} />
      </article>
    )
  }
  return (
    <button
      type="button"
      onClick={() => onPick(template)}
      disabled={isDisabled}
      className="flex h-full cursor-pointer flex-col gap-2 rounded-[14px] border border-line bg-surface p-[18px] text-left text-ink hover:border-line-heavy disabled:cursor-wait disabled:opacity-60"
    >
      <TemplateCardBody template={template} />
    </button>
  )
}

/** The rows every starter card has; `footer` (the install buttons of a waiting card) goes under the setup note. */
function TemplateCardBody({ template, footer }: { template: AgentTemplate; footer?: ReactNode }) {
  return (
    <>
      <span className="flex items-start justify-between gap-2">
        <span className="font-semibold">{template.title}</span>
        {template.kindLabel ? <span className="shrink-0 text-[11px] font-semibold text-brand-strong">{template.kindLabel}</span> : null}
      </span>
      <span className="leading-normal text-body">{template.description}</span>
      <span className="mt-auto flex flex-col gap-1.5 pt-1">
        <span role="list" aria-label={messages().newAgent.titleNeeds(template.title)} className="flex flex-wrap gap-1.5">
          {template.needs.map((need) => (
            <TemplateNeedChip key={need} label={need} />
          ))}
        </span>
        <span className="text-[12px] text-ink-2">{messages().newAgent.youllNeed}{' '}{template.setupNote}</span>
      </span>
      {footer}
      <span className="text-[12px] text-muted">{template.meta}</span>
    </>
  )
}

/**
 * Screen 02 · New agent. The empty-state home before any agent exists:
 * pick a kind, describe the job in plain words and press "Build agent",
 * or pick a template below to fill in the description and kind as a starting point
 * (`?template=<id>` opens it with that template already picked, e.g. from Home).
 * The chip under the prompt shows the real default model. A task agent can take files (the
 * "Attach files" button, or a drop anywhere on the form): the builder decides what each is for (an
 * example of the input, background for building, or knowledge for the agent), shows its decision
 * with a menu to change it, and asks when it cannot tell; "Build agent" waits for every answer.
 * Their paths go with the request. "Build agent" hands the request
 * (`{ buildRequest }` router state) to Generating (03), whatever the kind: the backend builds a
 * new agent of that kind, and a chatbot then opens its own setup (14). A "Ready to use" card of an
 * installed plugin skips all of that: the agent is made from the plugin's workflow and its
 * test form opens, with no model involved.
 */
export function NewAgentPage() {
  const navigate = useNavigate()
  const [searchParams] = useSearchParams()
  const [initialTemplate] = useState(() => findAgentTemplate(searchParams.get('template')))
  // Templates of installed plugins (e.g. the Upwork MCP preset); none when they cannot be read.
  const pluginTemplates = useAsyncData(listPluginTemplates, [])
  // A plugin installed from a card here (or anywhere) can make a waiting ready-made agent usable.
  const reloadPluginTemplates = pluginTemplates.reload
  useBackendSubscription(listenToPluginEvents, (pluginEvent) => {
    if (pluginEvent.type !== 'install_progress') void reloadPluginTemplates()
  })
  const [selectedKind, setSelectedKind] = useState<KindChoice>(initialTemplate?.kind ?? null)
  const [jobDescription, setJobDescription] = useState(initialTemplate ? templatePromptText(initialTemplate) : '')
  const jobDescriptionRef = useRef<HTMLTextAreaElement>(null)
  /** Files for a task agent (an Excel summary, a CV, a price list), each with a role the builder decided; optional. */
  const attached = useAttachedFiles(jobDescription)
  // Files go with a task agent, and with "Graphrt decides" (a file says what the job is about).
  const takesFiles = selectedKind === null || selectedKind === 'task'
  const fileCount = takesFiles ? attached.files.length : 0
  const waitingFiles = takesFiles ? filesWaitingForRole(attached.files) : []
  const canBuild = jobDescription.trim().length > 0 && waitingFiles.length === 0
  const locale = useLocale()
  /** Title of the ready-made agent being made; every card waits meanwhile. */
  const [makingTitle, setMakingTitle] = useState<string | null>(null)
  const [makeError, setMakeError] = useState<string | null>(null)
  /** How the agent is built on Graphrt Credit (best result or lower cost); none offered on other models. */
  const buildModes = useAsyncData(listBuildModes, [])
  const [buildMode, setBuildMode] = useState<string | null>(null)
  const withExampleFiles = takesFiles && (fileFieldsOf(attached.files).exampleFiles?.length ?? 0) > 0

  async function makeReadyAgent(template: AgentTemplate, readyAgent: NonNullable<AgentTemplate['readyAgent']>) {
    setMakingTitle(template.title)
    setMakeError(null)
    try {
      const agent = await createAgentFromPluginTemplate(readyAgent.plugin, readyAgent.templateId)
      navigate(agentPath('testRun', agent.id))
    } catch (createError) {
      setMakeError(messages().newAgent.couldNotMakeAgent(template.title, describeError(createError)))
      setMakingTitle(null)
    }
  }

  function handleTemplatePick(template: AgentTemplate) {
    if (template.readyAgent) {
      void makeReadyAgent(template, template.readyAgent)
      return
    }
    setSelectedKind(template.kind)
    setJobDescription(templatePromptText(template))
    jobDescriptionRef.current?.focus()
  }

  function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    if (!canBuild) return
    const buildRequest: BuildRequestLocationState['buildRequest'] = { description: jobDescription.trim(), kind: selectedKind }
    // Only a task agent (or an automatic choice) takes files; switching kind keeps them for switching back.
    if (takesFiles) Object.assign(buildRequest, fileFieldsOf(attached.files))
    // Only a mode the page offered goes with the request; the backend builds in its default mode otherwise.
    if (buildMode && buildModes.data?.modes.some((mode) => mode.id === buildMode)) buildRequest.mode = buildMode
    const locationState: BuildRequestLocationState = { buildRequest }
    navigate(routePaths.generating, { state: locationState })
  }

  return (
    <AppShell agents={{ kind: 'list' }} runnerStatus={messages().newAgent.onlineOpenaiConnected} mainClassName="flex flex-col items-center gap-12 px-8 pt-[72px] pb-12">
      <FileDropTarget
        accept={attachFileDropAccept}
        onDrop={(items) => attached.addPaths(items.map((item) => item.path))}
        acceptingText={messages().newAgent.attachFiles.dropHere}
        refusingText={messages().newAgent.attachFiles.cannotDrop}
        label={messages().shell.fileDrop.dropLabel(messages().newAgent.attachFiles.itemDescription)}
        disabled={!takesFiles}
        coversWindow
        overlayAlign="top"
        className="flex w-full flex-1 flex-col items-center gap-12"
      >
      <form onSubmit={handleSubmit} className="flex w-full flex-col gap-5">
        <div className="flex flex-col gap-2 text-center">
          <h1 className="m-0 text-[36px] font-semibold tracking-[-0.8px]">{messages().newAgent.whatShouldYourAgentDo}</h1>
          <p className="m-0 text-[15px] leading-normal text-body">{messages().newAgent.pageIntro}</p>
        </div>
        <CreditBannerFromBalance />
        <DefaultModelClosingNotice place="builder" />
        <label htmlFor="task" className="sr-only">
          {messages().newAgent.describeTheJob}
        </label>
        <div className="flex flex-col gap-3.5 rounded-[18px] border border-line-strong bg-surface px-[18px] pt-[18px] pb-3.5 focus-within:border-teal">
          <textarea
            id="task"
            ref={jobDescriptionRef}
            rows={5}
            value={jobDescription}
            placeholder={jobDescriptionPlaceholder()}
            onChange={(event) => setJobDescription(event.target.value)}
            className="resize-none border-0 bg-transparent text-[16px] leading-[1.6] text-ink outline-none placeholder:text-muted"
          />
          {takesFiles && <AttachedFilesList attached={attached} />}
          <div className="flex flex-wrap items-center justify-between gap-2.5">
            <div className="flex flex-wrap items-center gap-2">
              {takesFiles && <AttachFilesButton attached={attached} hasHint={fileCount === 0} />}
            </div>
            <div className="flex items-center gap-3">
              {!canBuild && waitingFiles.length === 0 && <span className="text-[12px] text-muted">{messages().newAgent.writeTheJobFirst}</span>}
              <button
                type="submit"
                disabled={!canBuild}
                className="flex h-10 cursor-pointer items-center gap-2 rounded-[9px] border-0 bg-teal px-[18px] text-[14px] font-semibold text-on-teal hover:brightness-95 disabled:cursor-not-allowed disabled:bg-chip disabled:text-muted disabled:hover:brightness-100"
              >
                {messages().newAgent.buildAgent}
                <Icon name="arrowRight" size={16} />
              </button>
            </div>
          </div>
        </div>
        {waitingFiles.length > 0 && (
          <p role="status" className="m-0 text-center text-[13px] font-medium text-danger">
            {messages().newAgent.attachFiles.needsAnswer(waitingFiles.length)}
          </p>
        )}
        <BuildModePicker modes={buildModes.data ?? null} selected={buildMode} withExampleFiles={withExampleFiles} onSelect={setBuildMode} />
        <p className="m-0 text-center text-[13px] text-muted">{messages().newAgent.notSureWhichKindJustDescribe}</p>
        <AdvancedOptions selectedKind={selectedKind} onSelectKind={setSelectedKind} />
      </form>

      <section aria-label={messages().newAgent.templates} className="flex w-full flex-col gap-3.5">
        <span className="font-semibold">{messages().newAgent.orStartFromATemplate}</span>
        {makingTitle && (
          <p role="status" className="m-0 text-[13px] text-body">
            {messages().newAgent.makingAgent(makingTitle)}
          </p>
        )}
        {makeError && (
          <p role="alert" className="m-0 text-[13px] text-danger">
            {makeError}
          </p>
        )}
        <div className="grid grid-cols-[repeat(auto-fill,minmax(260px,1fr))] gap-3">
          {[...agentTemplates, ...pluginTemplateCards(pluginTemplates.data ?? [], locale)].map((template) => (
            <TemplateCard key={template.id} template={template} isDisabled={makingTitle !== null} onPick={handleTemplatePick} />
          ))}
        </div>
      </section>
      </FileDropTarget>
    </AppShell>
  )
}
