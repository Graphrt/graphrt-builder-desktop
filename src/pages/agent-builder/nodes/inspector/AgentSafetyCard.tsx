import { SAFE_MAX_ITERATIONS, SAFE_MAX_TOOL_CALLS_PER_TURN, readAgentStepProfile, type AgentToolLabel } from '@/lib/agentStepProfile'
import { messages } from '@/i18n'
import { useInspector } from './InspectorContext'

function toolText(tool: AgentToolLabel): string {
  return tool.action ? `${tool.source} · ${tool.action}` : messages().agentSteps.wholePlugin(tool.source)
}

/**
 * One card that says what an agent step may do: the tools it may use, its limits, what it asks first and how it treats
 * personal data. Read only: the sections under it change them.
 */
export function AgentSafetyCard() {
  const { node } = useInspector()
  const t = messages().agentSteps
  const profile = readAgentStepProfile(node.config)
  const perRound = profile.maxToolCallsPerTurn === null ? t.noLimitPerRound : t.toolCallsPerRound(profile.maxToolCallsPerTurn)
  const pii = { block: t.piiBlock, warn: t.piiWarn, off: t.piiOff }[profile.piiGuard]
  const asks = profile.asksBeforeEveryTool ? [t.asksBeforeEveryTool] : profile.asksBefore.length > 0 ? profile.asksBefore.map(toolText) : [t.asksBeforeNothingListed]
  return (
    <section aria-label={t.cardTitle} className="flex flex-col gap-2 rounded-lg border border-line bg-subtle px-3 py-2.5 text-[13px]">
      <span className="font-semibold text-ink">{t.cardTitle}</span>
      <div className="flex flex-col gap-0.5">
        <span className="text-[12px] font-medium text-muted">{t.toolsHeading}</span>
        {profile.tools.length === 0 ? (
          <span className="text-body">{t.noTools}</span>
        ) : (
          <ul className="m-0 flex list-disc flex-col gap-0.5 pl-5 text-ink">
            {profile.tools.map((tool) => (
              <li key={tool.reference}>{toolText(tool)}</li>
            ))}
          </ul>
        )}
      </div>
      <span className="text-body">{t.limitsLine(profile.maxIterations, perRound)}</span>
      {profile.aboveSafeLimits && <span className="text-[12px] text-amber-strong">{t.aboveSafeLimits(SAFE_MAX_ITERATIONS, SAFE_MAX_TOOL_CALLS_PER_TURN)}</span>}
      {profile.tools.length > 0 && (
        <div className="flex flex-col gap-0.5">
          <span className="text-[12px] font-medium text-muted">{t.asksHeading}</span>
          <ul className="m-0 flex list-disc flex-col gap-0.5 pl-5 text-ink">
            {asks.map((ask) => (
              <li key={ask}>{ask}</li>
            ))}
          </ul>
        </div>
      )}
      <div className="flex flex-col gap-0.5">
        <span className="text-[12px] font-medium text-muted">{t.personalDataHeading}</span>
        <span className="text-body">{pii}</span>
      </div>
    </section>
  )
}
