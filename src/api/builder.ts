import { callBackend, createProgressChannel, hasRealBackend, notifyCreditRefusal } from './client'
import { sampleBuilderBackend } from './sampleBackend/builder'
import type { TestRunMode, TestRunReport } from './testRunTypes'
import type { Agent, BuilderMessage, BuildModes, BuildProgress, BuildRequest, ChatAttachments, ChatFileOutcome, FileRoleSuggestion, FlowSummary, RequestOrigin, RevisionResult } from './types'

/** Drafting agents from plain language and reading their steps. */

/**
 * A progress listener that also opens the Graphrt Credit dialog when the build waits for the person to confirm
 * an expensive step (the dialog's "Confirm and continue" lets the build go on from the same round).
 */
export function withCreditDialog(onProgress: (progress: BuildProgress) => void): (progress: BuildProgress) => void {
  return (progress) => {
    if (progress.credit) notifyCreditRefusal(progress.credit)
    onProgress(progress)
  }
}

/**
 * Drafts, validates and saves a new agent. `onProgress` receives each stage for screen 03.
 *
 * @throws BackendError - `missing_credentials` when no model provider is set up
 */
export async function buildAgent(request: BuildRequest, onProgress: (progress: BuildProgress) => void): Promise<Agent> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleBuilderBackend.buildAgent(request, onProgress)
  const onProgressChannel = await createProgressChannel(withCreditDialog(onProgress))
  return callBackend('build_agent', { request, onProgress: onProgressChannel })
}

/**
 * The build modes the New agent page offers, each with what a build costs. Only a builder on Graphrt Credit has
 * them, and only once the router serves their models: otherwise `modes` is empty and the page shows no choice.
 *
 * @returns The modes and the default one (Promise<BuildModes>)
 */
export function listBuildModes(): Promise<BuildModes> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleBuilderBackend.listBuildModes()
  return callBackend('list_build_modes')
}

/**
 * What each attached file is for (an example of the input, background for the builder, or knowledge
 * for the running agent), from its type, its name and the job's words. No model is called. A file the
 * words do not settle comes back with `role: null`: the screen asks the person.
 *
 * @param description - The job as written so far (string)
 * @param paths - Absolute paths in the desktop app, names in the browser preview (string[])
 * @returns One suggestion per path, in order (FileRoleSuggestion[])
 */
export function suggestFileRoles(description: string, paths: string[]): Promise<FileRoleSuggestion[]> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleBuilderBackend.suggestFileRoles(description, paths)
  return callBackend('suggest_file_roles', { description, paths })
}

/**
 * Applies a chat instruction ("make the message shorter") as a new version. Files and pictures
 * that came with it (`attachments`) go to the builder: a picture as image input, a document as
 * background for this conversation or as knowledge for the agent, which the builder decides and
 * says in its reply. A picture for a model that cannot look at pictures is refused, never dropped.
 *
 * @param origin - Whether the person typed the request or the app put it in the box; only a typed one may reach the plugin search on the server (RequestOrigin)
 * @param attachments - What the message carries; none for a plain request (ChatAttachments)
 * @throws BackendError - `invalid_input` naming the file that cannot be used
 */
export async function reviseAgent(agentId: string, instruction: string, origin: RequestOrigin, onProgress: (progress: BuildProgress) => void, attachments?: ChatAttachments): Promise<RevisionResult> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleBuilderBackend.reviseAgent(agentId, instruction, origin, onProgress, ...(attachments ? [attachments] : []))
  const onProgressChannel = await createProgressChannel(withCreditDialog(onProgress))
  return callBackend('revise_agent', { agentId, instruction, origin, attachments: attachments ?? null, onProgress: onProgressChannel })
}

/**
 * Checks files as they are attached to a chat message, so a refusal shows at once: one outcome
 * per file (paths first, then pasted pictures) with its kind, a small copy of a picture, or why
 * it cannot be sent (too large, not supported, the builder's model does not look at pictures).
 *
 * @param attachments - The files just added (ChatAttachments)
 * @param alreadyAttached - How many files the message holds already (number)
 * @returns One outcome per file, in order (ChatFileOutcome[])
 */
export function inspectBuilderAttachments(attachments: ChatAttachments, alreadyAttached: number): Promise<ChatFileOutcome[]> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleBuilderBackend.inspectBuilderAttachments(attachments, alreadyAttached)
  return callBackend('inspect_builder_attachments', { attachments, alreadyAttached })
}

/**
 * The person's answer to a build that asks before spending more (`BuildSpendNotice.question`).
 *
 * @param questionId - The question's id (string)
 * @param approve - True to let the build spend up to the amount asked (boolean)
 * @returns False when no build waits for this question any more (Promise<boolean>)
 */
export function answerBuildSpend(questionId: string, approve: boolean): Promise<boolean> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return Promise.resolve(false)
  return callBackend('answer_build_spend', { questionId, approve })
}

/**
 * "Stop the builder": cancels the agent's running chat change. Its `reviseAgent` call then
 * rejects with `stopped`, nothing is saved, the Nodes view can edit again and the chat
 * notes "Stopped by you".
 *
 * @returns False when no change was running (Promise<boolean>)
 */
export function stopAgentRevision(agentId: string): Promise<boolean> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleBuilderBackend.stopAgentRevision(agentId)
  return callBackend('stop_agent_revision', { agentId })
}

/** Steps, inputs and model providers of the agent's current version. */
export function getFlowSummary(agentId: string): Promise<FlowSummary> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleBuilderBackend.getFlowSummary(agentId)
  return callBackend('get_flow_summary', { agentId })
}

/**
 * The agent's saved builder chat (change requests and the builder's replies), oldest first.
 *
 * @param agentId - Agent whose chat to read (string)
 * @returns Saved messages, oldest first (BuilderMessage[])
 * @throws BackendError - `not_found` for an unknown agent
 */
export function listBuilderMessages(agentId: string): Promise<BuilderMessage[]> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleBuilderBackend.listBuilderMessages(agentId)
  return callBackend('list_builder_messages', { agentId })
}

/**
 * "Test run": runs the agent once on example input and previews what it would send. The default
 * (`fixture`) calls no model and reads nothing from outside; `real` uses the agent's real reads
 * and models. Nothing is ever sent. When a step fails the builder fixes it at most twice, so the
 * agent may be on a new version afterwards (`agentVersion`).
 *
 * @param agentId - Agent to test (string)
 * @param mode - `fixture` (default) or `real` (TestRunMode)
 * @param onProgress - Gets a stage message while it runs ("Trying the agent on sample data")
 * @returns What happened, for the preview card (Promise<TestRunReport>)
 */
export async function testRunAgent(agentId: string, mode: TestRunMode, onProgress: (progress: BuildProgress) => void): Promise<TestRunReport> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleBuilderBackend.testRunAgent(agentId, mode, onProgress)
  const onProgressChannel = await createProgressChannel(onProgress)
  return callBackend('test_run_agent', { agentId, mode, onProgress: onProgressChannel })
}
