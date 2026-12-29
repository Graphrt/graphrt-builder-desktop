/** Static option lists and labels for screen 22 · Settings. */

import type { LocalCliProvider, ModelChoice, ModelProvider } from '@/api/types'
import modelLifecycle from '@/lib/modelLifecycle.json'
import { getHost, hostCan, type HostCapability } from '@/host'
import { messages } from '@/i18n'

export type SettingsSectionKey = 'general' | 'runner' | 'notifications' | 'phone' | 'team' | 'privacy' | 'remote' | 'updates' | 'about'

export const settingsSectionKeys: readonly SettingsSectionKey[] = ['general', 'runner', 'notifications', 'phone', 'team', 'privacy', 'remote', 'updates', 'about']

/** The Settings sub-nav entries with their labels in the current language. */
export function listSettingsSections(): Array<{ key: SettingsSectionKey; label: string }> {
  const labels = messages().settings.sections
  return settingsSectionKeys.map((key) => ({ key, label: labels[key] }))
}

/**
 * Sections whose controls have no backend yet (the remote runner does not exist). The
 * desktop app hides them; the browser preview shows the full design. General holds the
 * language and the appearance, both real everywhere (see `./appearance`).
 */
export const previewOnlySettingsSections: readonly SettingsSectionKey[] = ['remote']

/**
 * What a section needs from the host. Graphrt Studio runs on the team server, so the sections
 * about this computer (the runner kept awake, phone access, joining a
 * team server, the local data folder, updates of the app) are not there.
 */
const settingsSectionNeeds: Partial<Record<SettingsSectionKey, HostCapability>> = {
  runner: 'backgroundRunner',
  phone: 'phoneAccess',
  team: 'teamServerSettings',
  privacy: 'localDataFolder',
  updates: 'updater',
}

/**
 * Whether the host can do what a Settings section is about. The browser preview shows the
 * whole design; Studio hides the sections about this computer.
 *
 * @example
 * canHostShowSettingsSection('phone') // false in Graphrt Studio
 */
export function canHostShowSettingsSection(key: SettingsSectionKey): boolean {
  const need = settingsSectionNeeds[key]
  return need === undefined || getHost().kind === 'sample' || hostCan(need)
}

export const modelFallbackKeys = ['ollama', 'pause'] as const
export type ModelFallbackKey = (typeof modelFallbackKeys)[number]
export const appearanceKeys = ['system', 'light', 'dark'] as const
export type AppearanceKey = (typeof appearanceKeys)[number]

/** Display names of the model providers. */
export const modelProviderNames: Record<ModelProvider, string> = {
  graphrt: 'Graphrt Credit',
  openai: 'OpenAI',
  anthropic: 'Anthropic',
  gemini: 'Google Gemini',
  deepseek: 'DeepSeek',
  'azure-openai': 'Azure OpenAI',
  bedrock: 'Amazon Bedrock',
  ollama: 'Ollama',
  get 'claude-code-cli'() {
    return messages().settings.onThisComputer('Claude Code')
  },
  get 'codex-cli'() {
    return messages().settings.onThisComputer('Codex')
  },
  get 'gemini-cli'() {
    return messages().settings.onThisComputer('Gemini CLI')
  },
  get 'cursor-cli'() {
    return messages().settings.onThisComputer('Cursor CLI')
  },
  get 'copilot-cli'() {
    return messages().settings.onThisComputer('GitHub Copilot CLI')
  },
  get 'opencode-cli'() {
    return messages().settings.onThisComputer('OpenCode')
  },
  get 'qwen-code-cli'() {
    return messages().settings.onThisComputer('Qwen Code')
  },
}

/** The local CLI providers, in the backend's order (`LocalCli::ALL`). */
export const localCliProviders: readonly LocalCliProvider[] = [
  'claude-code-cli',
  'codex-cli',
  'gemini-cli',
  'cursor-cli',
  'copilot-cli',
  'opencode-cli',
  'qwen-code-cli',
]

/** The local CLIs offered up front (Welcome cards, always shown on Connections). */
export const primaryLocalCliProviders: readonly LocalCliProvider[] = ['claude-code-cli', 'codex-cli']

/** The other local CLIs, behind "More AI tools on this computer" on Welcome. */
export const moreLocalCliProviders: readonly LocalCliProvider[] = localCliProviders.filter((provider) => !primaryLocalCliProviders.includes(provider))

/** Short names of the local CLIs ("Claude Code"), for sentences. */
export const localCliShortNames: Record<LocalCliProvider, string> = {
  'claude-code-cli': 'Claude Code',
  'codex-cli': 'Codex',
  'gemini-cli': 'Gemini CLI',
  'cursor-cli': 'Cursor CLI',
  'copilot-cli': 'GitHub Copilot CLI',
  'opencode-cli': 'OpenCode',
  'qwen-code-cli': 'Qwen Code',
}

/** The command a user types in Terminal to sign a local CLI in. */
export const localCliCommands: Record<LocalCliProvider, string> = {
  'claude-code-cli': 'claude',
  'codex-cli': 'codex',
  'gemini-cli': 'gemini',
  'cursor-cli': 'cursor-agent login',
  'copilot-cli': 'copilot',
  'opencode-cli': 'opencode auth login',
  'qwen-code-cli': 'qwen',
}

/** Whose plan a local CLI's usage counts against. */
export const localCliPlanNames: Record<LocalCliProvider, string> = {
  'claude-code-cli': 'Claude',
  'codex-cli': 'ChatGPT',
  'gemini-cli': 'Google (Gemini)',
  'cursor-cli': 'Cursor',
  'copilot-cli': 'GitHub Copilot',
  get 'opencode-cli'() {
    return messages().settings.aiProvider
  },
  'qwen-code-cli': 'Qwen',
}

/** The model id that means "use the CLI's own default model". */
export const localCliDefaultModelName = 'default'

/** True for the providers that run the user's own signed-in CLI. */
export function isLocalCliProvider(provider: string): provider is LocalCliProvider {
  return (localCliProviders as readonly string[]).includes(provider)
}

/**
 * The note every local CLI choice carries: Experimental, whose sign-in and plan it uses.
 *
 * @param provider - The local CLI (LocalCliProvider)
 * @returns One plain-language paragraph (string)
 */
export function describeLocalCliUsageNote(provider: LocalCliProvider): string {
  const t = messages().settings
  // Google ended Gemini CLI for free, AI Pro and Ultra accounts on 18 June 2026: it says which ones still work.
  if (provider === 'gemini-cli') return t.usageNoteGeminiCli
  const shortName = localCliShortNames[provider]
  const planText = provider === 'opencode-cli' ? t.usageNoteOpenCode : t.usageNotePlan(localCliPlanNames[provider])
  return t.usageNote(shortName, planText)
}

/** Id of the Graphrt Credit router model (`AUTO_MODEL` in `src-tauri/src/graphrt_credit/mod.rs`); routing and billing use this id, so it never changes. */
export const graphrtAutoModelName = 'graphrt-auto'

/** What people read for {@link graphrtAutoModelName}: a display label only, a brand name that is not translated. */
export const graphrtAutoModelLabel = 'Graphrt Router Model'

/**
 * The small model the backend recommends per key-based provider: `recommended` of `src/lib/modelLifecycle.json`,
 * the one file both the backend (`credentials::recommended_keyed_model`) and the screens read. Ollama has none: its
 * models depend on what is pulled locally.
 */
export const recommendedModels: ModelChoice[] = [
  { provider: 'graphrt', name: graphrtAutoModelName },
  ...(['openai', 'anthropic', 'gemini', 'deepseek'] as const).map((provider) => ({ provider, name: modelLifecycle.recommended[provider] })),
]

/** Run history retention choices: days, or null for forever. */
export const runHistoryRetentionChoices: ReadonlyArray<number | null> = [30, 90, null]

/** "30 days" / "Forever". */
export function describeRetention(retentionDays: number | null): string {
  const t = messages().settings
  if (retentionDays === null) return t.retentionForever
  return t.retentionDays(retentionDays)
}

/** Labels of the missed-run policy select, by backend value, in the current language. */
export function missedRunPolicyLabels(): Record<'run_once' | 'skip', string> {
  return messages().settings.missedRunOptions
}
