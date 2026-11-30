import { useState } from 'react'
import { setPluginToolRunsWithoutAsking } from '@/api/plugins'
import type { InstalledPlugin, PluginToolApproval, ToolApprovalKind } from '@/api/pluginTypes'
import { Badge, type BadgeTone } from '@/components/ui'
import { useT } from '@/i18n'
import { describeError } from '@/lib/agentDisplay'
import { humanizeArgumentName } from '@/pages/agent-run/approvalDisplay'
import { DetailSection } from './PluginDetailSections'

const kindTones: Readonly<Record<ToolApprovalKind, BadgeTone>> = { pays: 'danger', sends: 'amber', changes: 'neutral' }

interface ToolApprovalRowProps {
  approval: PluginToolApproval
  isSaving: boolean
  onChange: (asks: boolean) => void
}

function ToolApprovalRow({ approval, isSaving, onChange }: ToolApprovalRowProps) {
  const t = useT().plugins
  const kindLabels: Readonly<Record<ToolApprovalKind, string>> = { pays: t.toolPays, sends: t.toolSends, changes: t.toolChanges }
  const asks = !approval.runsWithoutAsking
  return (
    <li className="flex flex-col gap-1 py-2.5">
      <div className="flex flex-wrap items-center gap-2">
        <label className="inline-flex cursor-pointer items-center gap-2 text-[14px] font-medium text-ink">
          <input type="checkbox" checked={asks} disabled={isSaving} onChange={(event) => onChange(event.target.checked)} className="size-4 accent-ink" />
          {t.askBefore(humanizeArgumentName(approval.tool))}
        </label>
        <Badge tone={kindTones[approval.kind]}>{kindLabels[approval.kind]}</Badge>
        {!asks && <span className="text-[12px] font-medium text-amber-strong">{t.runsWithoutAsking}</span>}
        {isSaving && <span className="text-[12px] text-muted">{t.saving}</span>}
      </div>
      {approval.description && <span className="pl-6 text-[12px] text-muted">{approval.description}</span>}
      {!asks && approval.kind === 'pays' && <span className="pl-6 text-[12px] font-medium text-danger">{t.paysWithoutAskingWarning}</span>}
    </li>
  )
}

interface PluginToolApprovalsSectionProps {
  installed: InstalledPlugin
  /** Reloads the plugin list after a change (the plugin page's `usePlugins().reload`). */
  onChanged: () => Promise<unknown> | void
}

/**
 * "Asks you first" on a plugin's page: the tools that pay, send or change something, each with a
 * checkbox that is on while agents ask before using it. Turning one off lets it run without asking
 * in every agent (`set_plugin_tool_runs_without_asking`). Hidden for a plugin without such tools.
 */
export function PluginToolApprovalsSection({ installed, onChanged }: PluginToolApprovalsSectionProps) {
  const t = useT().plugins
  const [savingTool, setSavingTool] = useState<string | null>(null)
  const [errorMessage, setErrorMessage] = useState<string | null>(null)
  const approvals = installed.toolApprovals ?? []
  if (approvals.length === 0) return null

  async function handleChange(tool: string, asks: boolean) {
    setSavingTool(tool)
    setErrorMessage(null)
    try {
      await setPluginToolRunsWithoutAsking(installed.name, tool, !asks)
      await onChanged()
    } catch (saveError) {
      setErrorMessage(t.couldNotSave(describeError(saveError)))
    } finally {
      setSavingTool(null)
    }
  }

  return (
    <DetailSection title={t.askFirstSection} hint={t.askFirstHint}>
      <ul aria-label={t.askFirstSection} className="m-0 flex list-none flex-col divide-y divide-chip p-0">
        {approvals.map((approval) => (
          <ToolApprovalRow
            key={approval.tool}
            approval={approval}
            isSaving={savingTool === approval.tool}
            onChange={(asks) => void handleChange(approval.tool, asks)}
          />
        ))}
      </ul>
      {errorMessage && (
        <p role="alert" className="m-0 text-[12px] text-danger">
          {errorMessage}
        </p>
      )}
    </DetailSection>
  )
}
