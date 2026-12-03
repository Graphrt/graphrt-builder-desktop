import { useCallback, useEffect } from 'react'
import { useNavigate, useParams } from 'react-router-dom'
import type { AgentScheduleSettings } from '@/pages/schedule-agent/scheduleOptions'
import { useAgent } from '@/hooks/useAgent'
import { useFlowSummary } from '@/hooks/useFlowSummary'
import { useTriggers } from '@/hooks/useTriggers'
import { agentPath, routePaths, sampleAgentId } from '@/routes'
import { ScheduleBackdrop } from '@/pages/schedule-agent/ScheduleBackdrop'
import { ScheduleDialogForm, ScheduleDialogFrame } from '@/pages/schedule-agent/ScheduleDialogForm'
import { usePluginTriggerChoice } from '@/pages/schedule-agent/PluginTriggerField'
import { messages } from '@/i18n'

/** Closes the dialog when Escape is pressed anywhere on the page. */
function useCloseOnEscape(onClose: () => void) {
  useEffect(() => {
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') onClose()
    }
    window.addEventListener('keydown', handleKeyDown)
    return () => window.removeEventListener('keydown', handleKeyDown)
  }, [onClose])
}

/**
 * Screen 08 · Schedule the agent (`/agents/:agentId/schedule`).
 * A modal over the dimmed builder: pick when the agent runs and, for an agent that asks for
 * inputs, what each run uses. The title, the fields and the saved inputs all come from the agent
 * being scheduled; an agent without inputs saves none. The dialog opens with the schedule the agent
 * already has. "When" becomes a cron expression whose next fire times are previewed; "Activate
 * agent" saves the trigger and goes Home (09). Cancel, the close button and Escape go back to the
 * test result (07). Choosing "By hand" creates no trigger (and pauses a stored one).
 */
export function ScheduleAgentPage() {
  const navigate = useNavigate()
  const { agentId = sampleAgentId } = useParams()
  const agent = useAgent(agentId)
  const flowSummary = useFlowSummary(agentId)
  const triggers = useTriggers(agentId)
  const pluginTrigger = usePluginTriggerChoice(agentId)

  const closeDialog = useCallback(() => navigate(agentPath('runResult', agentId)), [navigate, agentId])
  useCloseOnEscape(closeDialog)

  const onActivated = (settings: AgentScheduleSettings, triggerId: string | null) =>
    navigate(routePaths.home, { state: { activatedSchedule: settings, triggerId } })

  const loadError = agent.error ?? flowSummary.error ?? triggers.error
  const isReady = agent.data !== null && flowSummary.data !== null && !triggers.isLoading

  return (
    <div className="relative box-border flex min-h-screen flex-wrap bg-canvas text-[14px] text-ink">
      <ScheduleBackdrop />
      <div className="absolute inset-0 box-border flex items-center justify-center overflow-y-auto bg-[rgba(24,24,27,0.45)] p-6">
        {isReady && agent.data && flowSummary.data ? (
          <ScheduleDialogForm
            key={agentId}
            agentId={agentId}
            agentName={agent.data.name}
            inputs={flowSummary.data.inputs}
            triggers={triggers.triggers}
            pluginTrigger={pluginTrigger}
            onClose={closeDialog}
            onActivated={onActivated}
          />
        ) : (
          <ScheduleDialogFrame agentName="" onClose={closeDialog}>
            {loadError ? (
              <div role="alert" className="rounded-xl border border-danger-soft px-4 py-3 text-[13px] text-danger">
                {messages().schedule.couldNotLoadTheAgent} {loadError.message}
              </div>
            ) : (
              <span className="text-body">{messages().schedule.loadingTheSchedule}</span>
            )}
          </ScheduleDialogFrame>
        )}
      </div>
    </div>
  )
}
