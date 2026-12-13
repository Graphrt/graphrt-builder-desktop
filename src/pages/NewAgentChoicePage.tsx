import { useEffect, useState, type ReactNode } from 'react'
import { Link, useNavigate } from 'react-router-dom'
import { createBlankAgent } from '@/api/agents'
import { canRecordBrowser, findBrowserRecorderPlugin } from '@/api/browserRecorder'
import { offersProjectImport } from '@/api/projects'
import { AppShell } from '@/components/layout'
import { Icon, LogoMark, type IconName } from '@/components/ui'
import { hostCan } from '@/host'
import { messages } from '@/i18n'
import { describeError } from '@/lib/agentDisplay'
import { agentPath, builderTabParam, importProjectPath, recordBrowserPath, routePaths } from '@/routes'

const cardClassName =
  'group flex h-full w-full cursor-pointer flex-col gap-3 rounded-[14px] border border-line bg-surface p-5 text-left text-ink no-underline hover:border-brand disabled:cursor-wait disabled:opacity-60'

/** One way to start: a teal icon, a short title, one line about it and a "go" cue. */
function ChoiceCardBody({ icon, title, description, cue }: { icon: IconName; title: string; description: string; cue: string }) {
  return (
    <>
      <span className="flex h-10 w-10 items-center justify-center rounded-[10px] bg-brand-soft text-brand">
        <Icon name={icon} size={20} />
      </span>
      <span className="text-[17px] font-semibold">{title}</span>
      <span className="leading-normal text-body">{description}</span>
      <span className="mt-auto flex items-center gap-1 pt-2 text-[13px] font-semibold text-brand group-hover:text-brand-strong">
        {cue}
        <Icon name="arrowRight" size={14} />
      </span>
    </>
  )
}

function ChoiceGrid({ children }: { children: ReactNode }) {
  return <div className="grid w-full grid-cols-[repeat(auto-fit,minmax(240px,1fr))] gap-4">{children}</div>
}

/**
 * Screen 02 · New agent. The first question: how do you want to start? Three cards, and a fourth to record a browser task (desktop app only; it installs its plugin when needed).
 * Import opens the project import (only where the app can read a folder), "Start from scratch"
 * makes an empty agent and opens its Nodes tab with no model involved, and "Describe it to AI"
 * opens the describe screen (02b) with the prompt and the templates.
 */
export function NewAgentChoicePage() {
  const navigate = useNavigate()
  const t = messages().newAgent.chooser
  const [isMaking, setIsMaking] = useState(false)
  const [makeError, setMakeError] = useState<string | null>(null)
  // Recording a browser task is offered where a window can open. Without the plugin the card says "Install and
  // record": the wizard installs it from the catalog, with its browser, and goes on.
  const offersRecording = canRecordBrowser()
  const [pluginInstalled, setPluginInstalled] = useState(false)

  useEffect(() => {
    let cancelled = false
    findBrowserRecorderPlugin()
      .then((plugin) => !cancelled && setPluginInstalled(plugin !== null))
      .catch(() => undefined)
    return () => {
      cancelled = true
    }
  }, [])

  async function startFromScratch() {
    setIsMaking(true)
    setMakeError(null)
    try {
      const agent = await createBlankAgent()
      navigate(agentPath('builder', agent.id, { [builderTabParam]: 'nodes' }))
    } catch (createError) {
      setMakeError(t.couldNotCreate(describeError(createError)))
      setIsMaking(false)
    }
  }

  return (
    <AppShell agents={{ kind: 'list' }} runnerStatus={messages().newAgent.onlineOpenaiConnected} mainClassName="flex flex-col items-center gap-8 px-8 pt-[72px] pb-12">
      <div className="flex w-full max-w-[960px] flex-col items-center gap-8">
        <header className="flex flex-col items-center gap-3 text-center">
          <LogoMark size={44} />
          <h1 className="m-0 text-[32px] font-semibold tracking-[-0.6px]">{t.heading}</h1>
          <p className="m-0 text-body">{t.subheading}</p>
        </header>
        <ChoiceGrid>
          {offersProjectImport() && (
            <Link to={importProjectPath} className={cardClassName}>
              <ChoiceCardBody icon="download" title={t.importTitle} description={hostCan('fileUploads') ? t.importDescriptionStudio : t.importDescription} cue={hostCan('fileUploads') ? t.importCueStudio : t.importCue} />
            </Link>
          )}
          <button type="button" onClick={() => void startFromScratch()} disabled={isMaking} className={cardClassName}>
            <ChoiceCardBody icon="edit" title={t.scratchTitle} description={t.scratchDescription} cue={isMaking ? t.scratchMaking : t.scratchCue} />
          </button>
          {offersRecording && (
            <Link to={recordBrowserPath} className={cardClassName}>
              <ChoiceCardBody icon="monitor" title={messages().browserRecorder.cardTitle} description={messages().browserRecorder.cardDescription} cue={pluginInstalled ? messages().browserRecorder.cardCue : messages().browserRecorder.cardCueInstall} />
            </Link>
          )}
          <Link to={routePaths.describeAgent} className={cardClassName}>
            <ChoiceCardBody icon="lightbulb" title={t.aiTitle} description={t.aiDescription} cue={t.aiCue} />
          </Link>
        </ChoiceGrid>
        {makeError && (
          <p role="alert" className="m-0 text-[13px] text-danger">
            {makeError}
          </p>
        )}
      </div>
    </AppShell>
  )
}
