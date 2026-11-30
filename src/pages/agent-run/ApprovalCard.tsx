import { useId, useState } from 'react'
import { Link, useInRouterContext } from 'react-router-dom'
import { joinClassNames } from '@/components/ui'
import { pluginSettingsPath } from '@/routes'
import type { ApprovalAnswer, PendingApproval, PendingToolCall } from '@/api/runReviewTypes'
import { useNow } from '@/hooks/useNow'
import { ApprovalFieldInput } from './ApprovalFieldInput'
import { approvalActionTitle, describeDeadline, describeToolName, describeToolPlugin, formatToolArguments, toolArgumentRows, toolCallImpact, type ToolCallImpact } from './approvalDisplay'
import { buildApprovalAnswer, findMissingRequiredFields, initialApprovalValues, splitApprovalPrompt, type ApprovalValues } from './approvalForm'
import { readablePrompt } from './readablePrompt'
import { messages } from '@/i18n'
import { VisualBlock } from '@/components/visuals/VisualBlock'
import type { UiBlock } from '@/components/visuals/uiBlockTypes'

/** Whether the card replaces the form and buttons: an Adaptive Card with its own submit buttons. */
export function cardAnswersQuestion(card: UiBlock | null | undefined): boolean {
  if (!card || card.$ui !== 'adaptive_card') return false
  const json = JSON.stringify(card.card)
  return json.includes('"Action.Submit"') || json.includes('"Action.Execute"')
}

interface ApprovalCardProps {
  approval: PendingApproval
  onAnswer: (answer: ApprovalAnswer) => void
  /** True while the answer is being sent; every button is disabled. */
  isSubmitting?: boolean
}

/** How often the "Expires in…" line refreshes. */
const deadlineRefreshMs = 30 * 1000

const primaryButtonClassNames =
  'h-10 cursor-pointer rounded-[9px] border-0 bg-ink px-[18px] text-[14px] font-semibold text-inverse hover:bg-ink-2 disabled:cursor-not-allowed disabled:opacity-50'
const secondaryButtonClassNames =
  'h-10 cursor-pointer rounded-[10px] border border-line-strong bg-surface px-4 text-[14px] font-medium text-ink hover:bg-subtle disabled:cursor-not-allowed disabled:opacity-50'

const impactBadgeClassNames: Record<ToolCallImpact, string> = {
  pays: 'border-danger/40 bg-danger/10 text-danger',
  sends: 'border-amber-line-2 bg-amber-tint text-amber-deep',
}

/** "What will be sent": each argument as a label and its value, text kept as the agent wrote it. */
function ToolArgumentList({ toolCall, impact }: { toolCall: PendingToolCall; impact: ToolCallImpact | null }) {
  const t = messages().agentRun
  const rows = toolArgumentRows(toolCall.arguments)
  const heading = impact === 'pays' ? t.whatWillBePaid : impact === 'sends' ? t.whatWillBeSent : t.whatTheToolGets
  const isPlainValue = rows.length === 0 && toolCall.arguments !== null && toolCall.arguments !== undefined && typeof toolCall.arguments !== 'object'
  return (
    <div className="flex flex-col gap-1.5">
      <span className="text-[12px] font-semibold tracking-wide text-muted uppercase">{heading}</span>
      {rows.length > 0 ? (
        <dl aria-label={heading} className="m-0 grid grid-cols-[minmax(0,max-content)_minmax(0,1fr)] gap-x-4 gap-y-1.5 rounded-[10px] border border-line bg-subtle px-3 py-2.5 text-[14px]">
          {rows.map((row) => (
            <div key={row.name} className="contents">
              <dt className="text-body">{row.label}</dt>
              <dd className="m-0 font-medium whitespace-pre-wrap text-ink [overflow-wrap:anywhere]">{row.value}</dd>
            </div>
          ))}
        </dl>
      ) : (
        <p className="m-0 text-[14px] whitespace-pre-wrap text-ink">{isPlainValue ? formatToolArguments(toolCall.arguments) : t.nothingToShow}</p>
      )}
    </div>
  )
}

/** Opens the plugin's page, where the tool can be set to run without asking (only inside the app's router). */
function RunWithoutAskingLink({ provider, pluginLabel }: { provider: string; pluginLabel: string }) {
  if (!useInRouterContext()) return null
  return (
    <Link to={pluginSettingsPath(provider)} className="self-start text-[12px] font-medium">
      {messages().agentRun.runWithoutAskingIn(pluginLabel)}
    </Link>
  )
}

/**
 * What the agent wants to do, for a business owner: whether it pays or sends (from the plugin's
 * declared effects), what exactly it sends or pays as label / value rows, that it cannot be taken
 * back, the agent's reason when given, and the tool with its raw arguments under Technical details.
 */
function ToolCallDetails({ toolCall }: { toolCall: PendingToolCall }) {
  const t = messages().agentRun
  const impact = toolCallImpact(toolCall)
  const pluginLabel = describeToolPlugin(toolCall)
  return (
    <div className="flex flex-col gap-3">
      <div className="flex flex-wrap items-center gap-2">
        {impact && (
          <span className={joinClassNames('inline-flex h-6 items-center rounded-full border px-2.5 text-[12px] font-semibold', impactBadgeClassNames[impact])}>
            {impact === 'pays' ? t.toolMovesMoney : t.toolSendsToPeople}
          </span>
        )}
        <span className="font-mono text-[12px] text-muted">{describeToolName(toolCall)}</span>
      </div>
      {toolCall.reason && <p className="m-0 text-[13px] text-body">{toolCall.reason}</p>}
      <ToolArgumentList toolCall={toolCall} impact={impact} />
      {impact && <p className="m-0 text-[13px] font-medium text-amber-strong">{impact === 'pays' ? t.payCannotBeUndone : t.sendCannotBeUndone}</p>}
      <details className="text-[12px] text-muted">
        <summary className="cursor-pointer select-none">{t.technicalDetails}</summary>
        <pre aria-label={t.toolArguments} className="mt-1.5 mb-0 max-h-64 overflow-auto rounded-[10px] border border-line bg-subtle px-3 py-2.5 font-mono text-[12px] leading-relaxed whitespace-pre-wrap text-ink-2">
          {formatToolArguments(toolCall.arguments)}
        </pre>
      </details>
      {toolCall.provider && pluginLabel && <RunWithoutAskingLink provider={toolCall.provider} pluginLabel={pluginLabel} />}
    </div>
  )
}

/**
 * The amber card shown when a run pauses for the user. For an "Ask me before continuing" step it
 * shows exactly what the pause carries: the rendered prompt (first line as the title), the form
 * fields with their defaults (editable) and one button per action, the first one primary; every
 * action is disabled while a required field is empty, as graphrt would reject the answer. For a
 * tool call an agent waits to make it shows the tool and its arguments with Allow / Decline.
 * A step with a time limit shows the time left and what happens then.
 */
export function ApprovalCard({ approval, onAnswer, isSubmitting = false }: ApprovalCardProps) {
  const titleId = useId()
  const [values, setValues] = useState<ApprovalValues>(() => initialApprovalValues(approval))
  const now = useNow(approval.expiresAt !== null, deadlineRefreshMs)
  const { heading, description } = splitApprovalPrompt(approval)
  const missingFields = findMissingRequiredFields(approval, values)
  const isAnswerBlocked = missingFields.length > 0 || isSubmitting
  const deadline = describeDeadline(approval, now)
  const card = approval.card ?? null
  const cardAnswers = cardAnswersQuestion(card)

  return (
    <section aria-labelledby={titleId} className="flex flex-col gap-3.5 rounded-2xl border-2 border-amber-line bg-surface p-5">
      <div className="flex flex-col gap-1">
        <h2 id={titleId} className="m-0 text-[18px] font-semibold">
          {heading}
        </h2>
        {description && <span className="whitespace-pre-wrap text-[13px] text-body">{readablePrompt(description)}</span>}
        {deadline && <span className="text-[12px] font-medium text-amber-strong">{deadline}</span>}
      </div>
      {approval.toolCall && <ToolCallDetails toolCall={approval.toolCall} />}
      {card && (
        <div className="rounded-xl border border-line bg-surface p-4">
          <VisualBlock
            block={card}
            bare
            answering={{ onSubmit: (submission) => onAnswer({ action: submission.action, values: submission.values }), answerActionIds: approval.actions.map((action) => action.id), isSubmitting }}
          />
        </div>
      )}
      {cardAnswers ? (
        <span className="text-[12px] text-muted">{messages().agentRun.pausedSafelyYouCanCloseThe}</span>
      ) : (
        <>
      {approval.fields.map((field) => (
        <ApprovalFieldInput
          key={field.name}
          field={field}
          value={values[field.name]}
          onChange={(fieldValue) => setValues((currentValues) => ({ ...currentValues, [field.name]: fieldValue }))}
        />
      ))}
      {missingFields.length > 0 && <p className="m-0 text-[12px] text-amber-strong">{messages().agentRun.fillIn}{' '}{missingFields.join(', ')} {messages().agentRun.toAnswer}</p>}
      <div className="flex flex-wrap items-center gap-2">
        {approval.actions.map((action, index) => (
          <button
            key={action.id}
            type="button"
            onClick={() => onAnswer(buildApprovalAnswer(approval, action.id, values))}
            disabled={isAnswerBlocked}
            className={index === 0 ? primaryButtonClassNames : secondaryButtonClassNames}
          >
            {approvalActionTitle(approval, action)}
          </button>
        ))}
        {approval.actions.length === 0 && <span className="text-[13px] text-body">{messages().agentRun.thisStepOffersNoAnswerTo}</span>}
        <span className="ml-auto text-[12px] text-muted">{messages().agentRun.pausedSafelyYouCanCloseThe}</span>
      </div>
        </>
      )}
    </section>
  )
}
