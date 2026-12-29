import type { Locale, Translation } from './types'
import { lib } from './locales/lib'
import { misc } from './locales/misc'
import { team } from './locales/team'
import { chatbot } from './locales/chatbot'
import { channels } from './locales/channels'
import { newAgent } from './locales/newAgent'
import { browserRecorder } from './locales/browserRecorder'
import { nodes } from './locales/nodes'
import { builder } from './locales/builder'
import { deploy } from './locales/deploy'
import { connections } from './locales/connections'
import { schedule } from './locales/schedule'
import { agentRun } from './locales/agentRun'
import { agentSteps } from './locales/agentSteps'
import { runs } from './locales/runs'
import { inbox } from './locales/inbox'
import { plugins } from './locales/plugins'
import { skills } from './locales/skills'
import { learning } from './locales/learning'
import { abilities } from './locales/abilities'
import { quality } from './locales/quality'
import { runTools } from './locales/runTools'
import { knowledge } from './locales/knowledge'
import { knowledgeConnectors } from './locales/knowledgeConnectors'
import { knowledgeIndexing } from './locales/knowledgeIndexing'
import { knowledgeRetrievalTest } from './locales/knowledgeRetrievalTest'
import { home } from './locales/home'
import { settings } from './locales/settings'
import { common } from './locales/common'
import { shell } from './locales/shell'
import { welcome } from './locales/welcome'
import { platform } from './locales/platform'
import { files } from './locales/files'
import { visuals } from './locales/visuals'
import { phoneAccess } from './locales/phoneAccess'
import { collab } from './locales/collab'
import { errorHelp } from './locales/errorHelp'
import { modelClosing } from './locales/modelClosing'
import { githubPush } from './locales/githubPush'
import { projects } from './locales/projects'
import { studio } from './locales/studio'
import { reportProblem } from './locales/reportProblem'
import { admin } from './locales/admin'
import { graphrtCredit } from './locales/graphrtCredit'
import { buildSpend } from './locales/buildSpend'
import { notifications } from './locales/notifications'

/**
 * Every dictionary of the app, by language. Add an area by importing its `defineMessages` pair
 * and listing it in both objects below (the completeness test checks they match).
 */
const english = {
  lib: lib.en,
  misc: misc.en,
  team: team.en,
  chatbot: chatbot.en,
  channels: channels.en,
  newAgent: newAgent.en,
  browserRecorder: browserRecorder.en,
  nodes: nodes.en,
  builder: builder.en,
  deploy: deploy.en,
  connections: connections.en,
  schedule: schedule.en,
  agentRun: agentRun.en,
  agentSteps: agentSteps.en,
  runs: runs.en,
  inbox: inbox.en,
  plugins: plugins.en,
  skills: skills.en,
  learning: learning.en,
  abilities: abilities.en,
  quality: quality.en,
  runTools: runTools.en,
  knowledge: knowledge.en,
  knowledgeConnectors: knowledgeConnectors.en,
  knowledgeIndexing: knowledgeIndexing.en,
  knowledgeRetrievalTest: knowledgeRetrievalTest.en,
  home: home.en,
  settings: settings.en,
  common: common.en,
  shell: shell.en,
  welcome: welcome.en,
  platform: platform.en,
  visuals: visuals.en,
  files: files.en,
  phoneAccess: phoneAccess.en,
  collab: collab.en,
  errorHelp: errorHelp.en,
  modelClosing: modelClosing.en,
  projects: projects.en,
  githubPush: githubPush.en,
  studio: studio.en,
  reportProblem: reportProblem.en,
  admin: admin.en,
  graphrtCredit: graphrtCredit.en,
  buildSpend: buildSpend.en,
  notifications: notifications.en,
}

export type Messages = Translation<typeof english>

const indonesian: Messages = {
  lib: lib.id,
  misc: misc.id,
  team: team.id,
  chatbot: chatbot.id,
  channels: channels.id,
  newAgent: newAgent.id,
  browserRecorder: browserRecorder.id,
  nodes: nodes.id,
  builder: builder.id,
  deploy: deploy.id,
  connections: connections.id,
  schedule: schedule.id,
  agentRun: agentRun.id,
  agentSteps: agentSteps.id,
  runs: runs.id,
  inbox: inbox.id,
  plugins: plugins.id,
  skills: skills.id,
  learning: learning.id,
  abilities: abilities.id,
  quality: quality.id,
  runTools: runTools.id,
  knowledge: knowledge.id,
  knowledgeConnectors: knowledgeConnectors.id,
  knowledgeIndexing: knowledgeIndexing.id,
  knowledgeRetrievalTest: knowledgeRetrievalTest.id,
  home: home.id,
  settings: settings.id,
  common: common.id,
  shell: shell.id,
  welcome: welcome.id,
  platform: platform.id,
  visuals: visuals.id,
  files: files.id,
  phoneAccess: phoneAccess.id,
  collab: collab.id,
  errorHelp: errorHelp.id,
  modelClosing: modelClosing.id,
  projects: projects.id,
  githubPush: githubPush.id,
  studio: studio.id,
  reportProblem: reportProblem.id,
  admin: admin.id,
  graphrtCredit: graphrtCredit.id,
  buildSpend: buildSpend.id,
  notifications: notifications.id,
}

export const dictionaries: Record<Locale, Messages> = { en: english, id: indonesian }
