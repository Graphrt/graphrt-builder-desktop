//! Shared state handed to every Tauri command.

use std::sync::Arc;

use crate::chains::ChainRunner;
use crate::credentials::CredentialStore;
use crate::engine::RunManager;
use crate::knowledge::KnowledgeService;
use crate::node_runtime::NodeRuntime;
use crate::scheduler::SchedulerHandle;
use crate::storage::Database;

#[derive(Debug)]
pub struct AppState {
    pub db: Arc<Database>,
    pub credentials: Arc<CredentialStore>,
    pub runs: Arc<RunManager>,
    /// Recordings of runs: kept, replayed without a model, compared.
    pub recordings: Arc<crate::recordings::RecordingStore>,
    /// Fixes of failed runs that wait for the person to approve or refuse them.
    pub heal: Arc<crate::heal::proposals::HealProposals>,
    pub scheduler: SchedulerHandle,
    pub conversations: Arc<crate::conversations::ConversationManager>,
    /// Starts the next agents of chains when runs finish.
    pub chains: Arc<ChainRunner>,
    pub knowledge: Arc<KnowledgeService>,
    /// The bundled Node plugins run on, and the Playwright browser cache.
    pub node_runtime: Arc<NodeRuntime>,
    /// Installed graphrt plugins (they run on `node_runtime`).
    pub plugins: Arc<crate::plugins::PluginService>,
    /// Record a task in a browser window and make an agent of it (New agent > Record a browser task).
    pub browser_recorder: Arc<crate::browser_recorder::BrowserRecorder>,
    /// Agent skills: the catalog's, the ones written here, and what each may use.
    pub skills: Arc<crate::skills::SkillService>,
    /// What agents learned: lessons, the ones waiting for the owner, feedback on runs.
    pub learning: Arc<crate::learning::LearningService>,
    /// What agents remember about the people they serve (long term memory).
    pub memory: Arc<crate::memory::MemoryService>,
    /// The chat models each connected provider offers (cached).
    pub model_catalog: Arc<crate::model_catalog::ModelCatalog>,
    /// Put it online: online accounts, deployments and the graphrt tools.
    pub deploy: Arc<crate::deploy::DeployService>,
    /// Tests, checks and releases of agents (what goes online is the release in use).
    pub quality: Arc<crate::quality::QualityService>,
    /// The agents' file workspaces: what people attach and the files agents make.
    pub agent_files: Arc<crate::agent_files::AgentFiles>,
    /// Plugin events that start agents (watchers run in the background).
    pub plugin_triggers: Arc<crate::plugin_triggers::PluginTriggerService>,
    /// Teams: the team server, sign in, shared agents kept in sync.
    pub collab: Arc<crate::collab::Collab>,
    /// Settings > Phone access: paired phones follow and answer this computer's runs.
    pub phone_access: Arc<crate::phone_access::PhoneAccess>,
    /// Chatbots' Telegram bots (long polling).
    pub telegram: Arc<crate::conversations::channels::telegram::TelegramService>,
    pub slack: Arc<crate::conversations::channels::slack::SlackService>,
    /// The personal WhatsApp as a chatbot channel.
    pub whatsapp_web: Arc<crate::conversations::channels::whatsapp_web::WhatsAppWebService>,
    /// WhatsApp Business of chatbots that run online.
    pub whatsapp_online: Arc<crate::conversations::channels::whatsapp_online::WhatsAppOnlineService>,
    pub teams_online: Arc<crate::conversations::channels::teams_online::TeamsOnlineService>,
    /// Slack (Events API) of chatbots that run online.
    pub slack_events: Arc<crate::conversations::channels::slack_events::SlackEventsService>,
    /// Everything people should hear about: the bell, and the ways outside the app.
    pub notifications: Arc<crate::notifications::NotificationCenter>,
    /// The folder of the data: where project copies (GitHub, uploaded zips) are made.
    pub data_dir: std::path::PathBuf,
}
