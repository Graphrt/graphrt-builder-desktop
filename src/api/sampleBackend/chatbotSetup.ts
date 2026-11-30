import type { ChatbotChannel, ChatbotSettings, ChatbotSetup } from '../chatbotSetupTypes'
import { sampleChatbotPersona, sampleHandoffRules } from '@/api/sampleBackend/fixtures/chatbotSetup'
import { sampleKnowledgeBackend } from './knowledge'
import { sampleSlackAccount, sampleTelegramAccount, sampleWhatsAppWebAgent } from './channels'
import { respondWith } from './sampleResponse'
import { listStoredAgents } from './sampleAgentStore'

/**
 * Sample chatbot setups for the browser preview and tests, kept in memory. The sample
 * "Catering assistant" is saved with the mockup's persona and answers from "Catering menu
 * and prices"; WhatsApp shows as connected so the preview looks like the design.
 * Call {@link resetSampleChatbotSetups} in tests to start from the seed.
 */

const sampleChatbotId = 'catering-assistant'

function buildSeedSettings(): Map<string, ChatbotSettings> {
  return new Map([
    [
      sampleChatbotId,
      {
        persona: { ...sampleChatbotPersona },
        handoffRules: { ...sampleHandoffRules },
        knowledgeBaseIds: ['menu-and-prices'],
        disabledChannels: [],
        checksReplies: true,
      },
    ],
  ])
}

let storedSettings = buildSeedSettings()

/** Puts the sample setups back to the seed. */
export function resetSampleChatbotSetups(): void {
  storedSettings = buildSeedSettings()
}

function describeChannels(agentId: string, settings: ChatbotSettings): ChatbotChannel[] {
  const isOn = (channel: string) => !settings.disabledChannels.includes(channel)
  const telegram = sampleTelegramAccount(agentId)
  const answersPersonal = sampleWhatsAppWebAgent() === agentId
  const slack = sampleSlackAccount(agentId)
  return [
    { id: 'telegram', name: 'Telegram', connected: telegram !== null, enabled: telegram !== null && isOn('telegram'), detail: telegram },
    { id: 'whatsapp', name: 'WhatsApp Business', connected: true, enabled: isOn('whatsapp'), detail: '+62 8•• •••• 1204 · same number as outreach' },
    { id: 'whatsapp-web', name: 'Personal WhatsApp', connected: answersPersonal, enabled: answersPersonal && isOn('whatsapp-web'), detail: null },
    { id: 'slack', name: 'Slack', connected: slack !== null, enabled: slack !== null && isOn('slack'), detail: slack },
    { id: 'teams', name: 'Microsoft Teams', connected: false, enabled: false, detail: null },
  ]
}

/** A never-saved chatbot starts from what the owner asked for (its description), like the desktop backend. */
function defaultSettings(agentId: string): ChatbotSettings {
  const agent = listStoredAgents().find((storedAgent) => storedAgent.id === agentId)
  return {
    persona: { displayName: '', tone: '', instructions: agent?.description.trim() ?? '' },
    handoffRules: { asksForPerson: true, notInKnowledge: true, orderReady: true, soundsUpset: true },
    knowledgeBaseIds: [],
    disabledChannels: [],
    checksReplies: true,
  }
}

function cloneSettings(settings: ChatbotSettings): ChatbotSettings {
  return JSON.parse(JSON.stringify(settings)) as ChatbotSettings
}

function readSetup(agentId: string): ChatbotSetup {
  const saved = storedSettings.get(agentId)
  const settings = cloneSettings(saved ?? defaultSettings(agentId))
  return { agentId, settings, isSaved: saved !== undefined, channels: describeChannels(agentId, settings) }
}

function saveSetup(agentId: string, settings: ChatbotSettings): ChatbotSetup {
  storedSettings.set(agentId, cloneSettings(settings))
  return readSetup(agentId)
}

export const sampleChatbotSetupBackend = {
  getChatbotSetup: (agentId: string): Promise<ChatbotSetup> => respondWith(() => readSetup(agentId)),
  saveChatbotSettings: (agentId: string, settings: ChatbotSettings): Promise<ChatbotSetup> => respondWith(() => saveSetup(agentId, settings)),
  attachChatbotKnowledge: async (agentId: string, knowledgeBaseId: string): Promise<ChatbotSetup> => {
    await sampleKnowledgeBackend.getKnowledgeBase(knowledgeBaseId)
    const settings = readSetup(agentId).settings
    const knowledgeBaseIds = settings.knowledgeBaseIds.includes(knowledgeBaseId) ? settings.knowledgeBaseIds : [...settings.knowledgeBaseIds, knowledgeBaseId]
    return saveSetup(agentId, { ...settings, knowledgeBaseIds })
  },
  detachChatbotKnowledge: (agentId: string, knowledgeBaseId: string): Promise<ChatbotSetup> =>
    respondWith(() => {
      const settings = readSetup(agentId).settings
      return saveSetup(agentId, { ...settings, knowledgeBaseIds: settings.knowledgeBaseIds.filter((attachedId) => attachedId !== knowledgeBaseId) })
    }),
}
