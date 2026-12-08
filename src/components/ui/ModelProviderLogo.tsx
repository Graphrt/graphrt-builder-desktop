import type { ModelProvider } from '@/api/types'
import { joinClassNames } from './cn'
import { LogoMark } from './Logo'
import { modelProviderMarks } from './modelProviderMarks'

type MarkKey = keyof typeof modelProviderMarks

/** Which bundled mark a provider shows; providers without a mark (and the clouds) get a neutral glyph. */
const markOf: Partial<Record<ModelProvider, MarkKey>> = {
  openai: 'openai',
  anthropic: 'anthropic',
  gemini: 'gemini',
  ollama: 'ollama',
  'codex-cli': 'openai',
  'gemini-cli': 'gemini',
  'claude-code-cli': 'claude',
  'copilot-cli': 'copilot',
}

const cloudProviders: ReadonlySet<ModelProvider> = new Set<ModelProvider>(['azure-openai', 'bedrock'])
const neutralCloudPath = 'M7 18a5 5 0 0 1-.6-9.96A6 6 0 0 1 17.8 9.1 4.5 4.5 0 0 1 17.5 18H7z'
const neutralChipPath = 'M9 3v3M15 3v3M9 18v3M15 18v3M3 9h3M3 15h3M18 9h3M18 15h3M7 6h10a1 1 0 0 1 1 1v10a1 1 0 0 1-1 1H7a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1zM10 10h4v4h-4z'

/**
 * The logo of a model provider as a small tile, for pickers: the real Graphrt mark for Graphrt Credit, the
 * provider's own mark when one is bundled, a neutral cloud for Azure OpenAI and Amazon Bedrock, and a neutral chip otherwise.
 * Decorative: the provider's name is always written next to it.
 */
export function ModelProviderLogo({ provider, size = 20, className }: { provider: ModelProvider | (string & {}); size?: number; className?: string }) {
  if (provider === 'graphrt') return <LogoMark size={size} className={joinClassNames('shrink-0 rounded-[6px]', className)} />
  const markKey = markOf[provider as ModelProvider]
  const mark = markKey ? modelProviderMarks[markKey] : undefined
  const glyphSize = Math.round(size * 0.62)
  return (
    <span
      aria-hidden="true"
      data-provider-logo={provider}
      style={{ width: size, height: size, backgroundColor: mark ? '#FFFFFF' : undefined }}
      className={joinClassNames('inline-flex shrink-0 items-center justify-center rounded-[6px] border border-line bg-surface', className)}
    >
      {mark ? (
        <svg width={glyphSize} height={glyphSize} viewBox="0 0 24 24" fill={mark.color}>
          <path d={mark.path} />
        </svg>
      ) : (
        <svg width={glyphSize} height={glyphSize} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" className="text-muted">
          <path d={cloudProviders.has(provider as ModelProvider) ? neutralCloudPath : neutralChipPath} />
        </svg>
      )}
    </span>
  )
}
