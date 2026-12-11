//! Producers for everything that is not a run or a chat: deploys, plugins, knowledge bases,
//! teammates' changes, the Graphrt credit and the app update. Each decorates the event sink
//! of its service (the event still goes to the window unchanged) and publishes a notification
//! when the event is one a person should hear about.

use std::sync::Arc;

use super::{NotificationCenter, NotificationDraft, NotificationKind, NotificationTarget, Severity};
use crate::collab::CollabEvents;
use crate::deploy::cli::{DeployStep, StepStatus};
use crate::deploy::{DeployEvent, DeployEventSink};
use crate::desktop::app_settings::AppSettings;
use crate::graphrt_credit::balance::CreditBalance;
use crate::knowledge::events::{KnowledgeEvent, KnowledgeEventSink};
use crate::knowledge::models::KnowledgeBaseStatus;
use crate::plugins::events::PluginEventSink;
use crate::plugins::models::{PluginEvent, PluginInstallStage};
use crate::storage::Database;

fn strings(db: &Database) -> crate::desktop::ui_language::UiStrings {
    AppSettings::load_or_default(db).ui_strings()
}

fn agent_name(db: &Database, agent_id: &str, strings: crate::desktop::ui_language::UiStrings) -> String {
    db.get_agent(agent_id).map(|agent| agent.name).unwrap_or_else(|_| strings.unknown_agent().to_owned())
}

/// Tells people when an agent went online, or could not.
#[derive(Debug)]
pub struct NotifyingDeploySink {
    inner: Arc<dyn DeployEventSink>,
    center: Arc<NotificationCenter>,
    db: Arc<Database>,
}

impl NotifyingDeploySink {
    pub fn new(inner: Arc<dyn DeployEventSink>, center: Arc<NotificationCenter>, db: Arc<Database>) -> Self {
        Self { inner, center, db }
    }
}

impl DeployEventSink for NotifyingDeploySink {
    fn send(&self, event: DeployEvent) {
        let outcome = match &event {
            DeployEvent::Step { agent_id, step: DeployStep::Checking, status: StepStatus::Done, .. } => {
                Some((agent_id.clone(), true))
            }
            DeployEvent::Step { agent_id, status: StepStatus::Failed, .. } => Some((agent_id.clone(), false)),
            _ => None,
        };
        self.inner.send(event);
        let Some((agent_id, is_online)) = outcome else { return };
        let strings = strings(&self.db);
        let name = agent_name(&self.db, &agent_id, strings);
        let draft = if is_online {
            NotificationDraft::new(
                NotificationKind::Deploy,
                Severity::Success,
                strings.deploy_ready_title(&name),
                strings.deploy_ready_body(),
            )
        } else {
            NotificationDraft::new(
                NotificationKind::Deploy,
                Severity::Error,
                strings.deploy_failed_title(&name),
                strings.deploy_failed_body(),
            )
        };
        self.center.publish(draft.with_target(NotificationTarget::Deploy { agent_id }));
    }
}

/// Tells people when a plugin was installed, or broke.
#[derive(Debug)]
pub struct NotifyingPluginSink {
    inner: Arc<dyn PluginEventSink>,
    center: Arc<NotificationCenter>,
    db: Arc<Database>,
}

impl NotifyingPluginSink {
    pub fn new(inner: Arc<dyn PluginEventSink>, center: Arc<NotificationCenter>, db: Arc<Database>) -> Self {
        Self { inner, center, db }
    }
}

impl PluginEventSink for NotifyingPluginSink {
    fn send(&self, event: PluginEvent) {
        let draft = match &event {
            PluginEvent::InstallProgress { name, stage: PluginInstallStage::Done, .. } => {
                let strings = strings(&self.db);
                Some(
                    NotificationDraft::new(
                        NotificationKind::Plugin,
                        Severity::Success,
                        strings.plugin_installed_title(name),
                        "",
                    )
                    .with_dedupe_key(format!("plugin-installed:{name}")),
                )
            }
            PluginEvent::InstallProgress { name, stage: PluginInstallStage::Failed, message, .. } => {
                Some(plugin_problem(&self.db, name, message.as_deref()))
            }
            PluginEvent::LoadError { name, message } => Some(plugin_problem(&self.db, name, Some(message))),
            PluginEvent::TurnedOffForSafety { name, display_name } => {
                let strings = strings(&self.db);
                Some(
                    NotificationDraft::new(
                        NotificationKind::Plugin,
                        Severity::Error,
                        strings.plugin_turned_off_title(display_name),
                        strings.plugin_turned_off_body(),
                    )
                    .with_dedupe_key(format!("plugin-turned-off:{name}")),
                )
            }
            PluginEvent::TurnedOnAgain { name, display_name } => {
                let strings = strings(&self.db);
                Some(
                    NotificationDraft::new(
                        NotificationKind::Plugin,
                        Severity::Success,
                        strings.plugin_turned_on_again_title(display_name),
                        "",
                    )
                    .with_dedupe_key(format!("plugin-turned-on:{name}")),
                )
            }
            _ => None,
        };
        self.inner.send(event);
        if let Some(draft) = draft {
            self.center.publish(draft.with_target(NotificationTarget::Plugins));
        }
    }
}

fn plugin_problem(db: &Database, name: &str, message: Option<&str>) -> NotificationDraft {
    let strings = strings(db);
    let body = message
        .filter(|text| !text.trim().is_empty())
        .map_or_else(|| strings.plugin_problem_body().to_owned(), shorten);
    NotificationDraft::new(NotificationKind::Plugin, Severity::Error, strings.plugin_problem_title(name), body)
        .with_dedupe_key(format!("plugin-problem:{name}"))
}

/// The first 200 characters of `text` on one line.
fn shorten(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= 200 {
        return line;
    }
    let mut short: String = line.chars().take(199).collect();
    short.push('…');
    short
}

/// Tells people when a knowledge base finished reading its sources.
#[derive(Debug)]
pub struct NotifyingKnowledgeSink {
    inner: Arc<dyn KnowledgeEventSink>,
    center: Arc<NotificationCenter>,
    db: Arc<Database>,
}

impl NotifyingKnowledgeSink {
    pub fn new(inner: Arc<dyn KnowledgeEventSink>, center: Arc<NotificationCenter>, db: Arc<Database>) -> Self {
        Self { inner, center, db }
    }
}

impl KnowledgeEventSink for NotifyingKnowledgeSink {
    fn send(&self, event: KnowledgeEvent) {
        let finished = match &event {
            KnowledgeEvent::SyncFinished { knowledge_base, .. } => Some(knowledge_base.clone()),
            _ => None,
        };
        self.inner.send(event);
        let Some(base) = finished else { return };
        let strings = strings(&self.db);
        let draft = match base.status {
            KnowledgeBaseStatus::UpToDate => NotificationDraft::new(
                NotificationKind::Change,
                Severity::Success,
                strings.knowledge_ready_title(&base.name),
                strings.knowledge_ready_body(usize::try_from(base.file_count + base.website_count).unwrap_or(0)),
            ),
            KnowledgeBaseStatus::NeedsAttention => NotificationDraft::new(
                NotificationKind::Change,
                Severity::Warning,
                strings.knowledge_failed_title(&base.name),
                strings.knowledge_failed_body(),
            ),
            KnowledgeBaseStatus::Empty | KnowledgeBaseStatus::Syncing => return,
        };
        self.center.publish(
            draft
                .with_target(NotificationTarget::Knowledge { knowledge_base_id: base.id.clone() })
                .with_dedupe_key(format!("knowledge:{}", base.id)),
        );
    }
}

/// Tells people when someone else changed a shared agent (a burst of saves is one row).
#[derive(Debug)]
pub struct NotifyingCollabEvents {
    inner: Arc<dyn CollabEvents>,
    center: Arc<NotificationCenter>,
    db: Arc<Database>,
}

impl NotifyingCollabEvents {
    pub fn new(inner: Arc<dyn CollabEvents>, center: Arc<NotificationCenter>, db: Arc<Database>) -> Self {
        Self { inner, center, db }
    }
}

impl CollabEvents for NotifyingCollabEvents {
    fn changed(&self, agent_id: &str, by: Option<&str>) {
        self.inner.changed(agent_id, by);
        let Some(person) = by else { return };
        self.center.publish(teammate_changed_draft(&self.db, agent_id, person));
    }

    fn agent(&self, agent_id: &str) {
        self.inner.agent(agent_id);
    }
}

/// "Ayu changed Catering assistant", one unread row per agent.
pub fn teammate_changed_draft(db: &Database, agent_id: &str, person: &str) -> NotificationDraft {
    let strings = strings(db);
    let person = if person.trim().is_empty() { strings.someone() } else { person.trim() };
    let name = agent_name(db, agent_id, strings);
    NotificationDraft::new(
        NotificationKind::Change,
        Severity::Info,
        strings.teammate_changed_title(person, &name),
        strings.teammate_changed_body(),
    )
    .with_target(NotificationTarget::Agent { agent_id: agent_id.to_owned() })
    .with_dedupe_key(format!("agent-changed:{agent_id}"))
}

/// How much of the Graphrt credit is left, as far as a person needs to be told.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CreditLevel {
    Fine,
    Low,
    Empty,
}

impl CreditLevel {
    pub fn of(balance: &CreditBalance) -> Self {
        if balance.credits <= 0 {
            Self::Empty
        } else if balance.low {
            Self::Low
        } else {
            Self::Fine
        }
    }

    fn stored(self) -> &'static str {
        match self {
            Self::Fine => "fine",
            Self::Low => "low",
            Self::Empty => "empty",
        }
    }
}

const KEY_CREDIT_LEVEL: &str = "notifications.credit_level";

/// Says "low" or "empty" once per episode: when the balance gets worse than the last time it was
/// seen, never again while it stays there; a top-up resets it. Returns whether something was published.
pub fn note_credit_balance(center: &NotificationCenter, db: &Database, balance: &CreditBalance) -> bool {
    let level = CreditLevel::of(balance);
    let previous = db.get_setting(KEY_CREDIT_LEVEL).ok().flatten().unwrap_or_default();
    if previous == level.stored() {
        return false;
    }
    if let Err(error) = db.set_setting(KEY_CREDIT_LEVEL, level.stored()) {
        log::warn!("could not remember the credit level: {error}");
        return false;
    }
    let strings = strings(db);
    let draft = match level {
        CreditLevel::Fine => return false,
        // Already told "empty" and still not fine: a rise to "low" is not news.
        CreditLevel::Low if previous == CreditLevel::Empty.stored() => return false,
        CreditLevel::Low => NotificationDraft::new(
            NotificationKind::Credit,
            Severity::Warning,
            strings.credit_low_title(),
            strings.credit_low_body(&strings.format_credits(balance.credits)),
        ),
        CreditLevel::Empty => NotificationDraft::new(
            NotificationKind::Credit,
            Severity::Error,
            strings.credit_empty_title(),
            strings.credit_empty_body(),
        ),
    };
    center.publish(draft.with_target(NotificationTarget::Models).with_dedupe_key("credit"));
    true
}

/// The text of "an update is available / ready" (the window finds out, the center tells).
pub fn publish_update_notice(
    center: &NotificationCenter,
    db: &Database,
    version: &str,
    is_ready: bool,
) -> Option<super::Notification> {
    let strings = strings(db);
    let (title, body) = if is_ready {
        (strings.update_ready_title(version), strings.update_ready_body())
    } else {
        (strings.update_available_title(version), strings.update_available_body())
    };
    center.publish(
        NotificationDraft::new(NotificationKind::AppUpdate, Severity::Info, title, body)
            .with_target(NotificationTarget::Settings { section: "updates".into() })
            .with_dedupe_key(format!("update:{version}:{}", if is_ready { "ready" } else { "available" })),
    )
}

/// How often the balance is looked at in the background.
const CREDIT_WATCH_INTERVAL: std::time::Duration = std::time::Duration::from_secs(30 * 60);
/// The first look waits this long, so start-up has the network to itself.
const CREDIT_WATCH_FIRST_LOOK: std::time::Duration = std::time::Duration::from_secs(60);

/// Looks at the Graphrt credit now and then (only while Graphrt Credit is connected), so "low"
/// and "empty" reach people who are not on a screen that shows the balance.
pub fn spawn_credit_watch(
    center: Arc<NotificationCenter>,
    db: Arc<Database>,
    credentials: Arc<crate::credentials::CredentialStore>,
) {
    crate::host::spawn(async move {
        tokio::time::sleep(CREDIT_WATCH_FIRST_LOOK).await;
        let mut ticker = tokio::time::interval(CREDIT_WATCH_INTERVAL);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            ticker.tick().await;
            look_at_credit(&center, &db, &credentials).await;
        }
    });
}

async fn look_at_credit(
    center: &NotificationCenter,
    db: &Arc<Database>,
    credentials: &Arc<crate::credentials::CredentialStore>,
) {
    let (read_db, read_credentials) = (db.clone(), credentials.clone());
    let setup = crate::host::spawn_blocking(move || {
        let Some(token) = read_credentials.read_api_key(crate::credentials::ModelProvider::Graphrt)? else {
            return Ok(None);
        };
        Ok::<_, crate::error::AppError>(Some((crate::graphrt_credit::RouterConfig::load(&read_db)?, token)))
    })
    .await;
    let (config, token) = match setup {
        Ok(Ok(Some(found))) => found,
        Ok(Ok(None)) => return,
        Ok(Err(error)) => return log::warn!("credit check: could not read the connection: {error}"),
        Err(error) => return log::warn!("credit check stopped: {error}"),
    };
    match crate::graphrt_credit::balance::fetch(&config, &token).await {
        Ok(balance) => {
            note_credit_balance(center, db, &balance);
        }
        Err(error) => log::info!("credit check: the balance could not be read: {error}"),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use crate::host::BroadcastEvents;
    use crate::knowledge::models::{EmbeddingChoice, KnowledgeBase, KnowledgeSettings};
    use crate::notifications::{Notification, NotificationChannel};
    use crate::storage::models::{AgentKind, NewAgent};

    #[derive(Debug, Default)]
    struct Outside {
        shown: Mutex<Vec<Notification>>,
    }

    impl NotificationChannel for Outside {
        fn name(&self) -> &'static str {
            "outside"
        }

        fn deliver(&self, notification: &Notification) {
            self.shown.lock().unwrap().push(notification.clone());
        }
    }

    #[derive(Debug)]
    struct Passed<T> {
        count: Mutex<usize>,
        marker: std::marker::PhantomData<fn() -> T>,
    }

    impl<T> Default for Passed<T> {
        fn default() -> Self {
            Self { count: Mutex::new(0), marker: std::marker::PhantomData }
        }
    }

    impl DeployEventSink for Passed<DeployEvent> {
        fn send(&self, _event: DeployEvent) {
            *self.count.lock().unwrap() += 1;
        }
    }

    impl PluginEventSink for Passed<PluginEvent> {
        fn send(&self, _event: PluginEvent) {
            *self.count.lock().unwrap() += 1;
        }
    }

    impl KnowledgeEventSink for Passed<KnowledgeEvent> {
        fn send(&self, _event: KnowledgeEvent) {
            *self.count.lock().unwrap() += 1;
        }
    }

    impl CollabEvents for Passed<()> {
        fn changed(&self, _agent_id: &str, _by: Option<&str>) {
            *self.count.lock().unwrap() += 1;
        }

        fn agent(&self, _agent_id: &str) {}
    }

    struct Fixture {
        db: Arc<Database>,
        center: Arc<NotificationCenter>,
        outside: Arc<Outside>,
        agent_id: String,
    }

    fn fixture() -> Fixture {
        let db = Arc::new(Database::open_in_memory().unwrap());
        let center = Arc::new(NotificationCenter::new(
            db.clone(),
            crate::host::EventHandle::new(Arc::new(BroadcastEvents::new())),
        ));
        let outside = Arc::new(Outside::default());
        center.add_channel(outside.clone());
        let agent = db
            .create_agent(NewAgent {
                name: "Catering assistant".into(),
                kind: AgentKind::Chatbot,
                description: String::new(),
                flow_yaml: "nodes: []".into(),
            })
            .unwrap();
        Fixture { db, center, outside, agent_id: agent.id }
    }

    fn titles(fixture: &Fixture) -> Vec<String> {
        fixture.center.list(false, 20).unwrap().into_iter().map(|notification| notification.title).collect()
    }

    fn step(agent_id: &str, step: DeployStep, status: StepStatus) -> DeployEvent {
        DeployEvent::Step { agent_id: agent_id.to_owned(), step, status, message: None }
    }

    #[test]
    fn a_deploy_that_passed_its_check_says_online_and_a_failed_step_says_why_to_look() {
        let fixture = fixture();
        let passed = Arc::new(Passed::<DeployEvent>::default());
        let sink = NotifyingDeploySink::new(passed.clone(), fixture.center.clone(), fixture.db.clone());
        sink.send(step(&fixture.agent_id, DeployStep::Starting, StepStatus::Done));
        sink.send(step(&fixture.agent_id, DeployStep::Checking, StepStatus::Running));
        assert!(titles(&fixture).is_empty(), "steps on the way say nothing");
        sink.send(step(&fixture.agent_id, DeployStep::Checking, StepStatus::Done));
        sink.send(step(&fixture.agent_id, DeployStep::Starting, StepStatus::Failed));
        sink.send(DeployEvent::Log { agent_id: fixture.agent_id.clone(), line: "x".into() });
        assert_eq!(titles(&fixture), ["Catering assistant could not go online", "Catering assistant is online"]);
        assert_eq!(*passed.count.lock().unwrap(), 5, "every event is passed on");
        let notifications = fixture.center.list(false, 20).unwrap();
        assert_eq!(notifications[0].target, NotificationTarget::Deploy { agent_id: fixture.agent_id.clone() });
        assert_eq!(fixture.outside.shown.lock().unwrap().len(), 2, "deploys reach outside by default");
    }

    #[test]
    fn a_plugin_that_broke_is_told_once_while_unread() {
        let fixture = fixture();
        let passed = Arc::new(Passed::<PluginEvent>::default());
        let sink = NotifyingPluginSink::new(passed, fixture.center.clone(), fixture.db.clone());
        sink.send(PluginEvent::PluginsChanged);
        sink.send(PluginEvent::InstallProgress {
            name: "gmail".into(),
            stage: PluginInstallStage::Downloading,
            received_bytes: None,
            total_bytes: None,
            message: None,
        });
        sink.send(PluginEvent::LoadError { name: "gmail".into(), message: "needs   a newer\nNode".into() });
        sink.send(PluginEvent::LoadError { name: "gmail".into(), message: "again".into() });
        sink.send(PluginEvent::InstallProgress {
            name: "gmail".into(),
            stage: PluginInstallStage::Done,
            received_bytes: None,
            total_bytes: None,
            message: None,
        });
        let notifications = fixture.center.list(false, 20).unwrap();
        assert_eq!(notifications.len(), 2);
        assert_eq!(notifications[1].title, "gmail has a problem");
        assert_eq!(notifications[1].body, "again", "the repeat replaced the words");
        assert_eq!(notifications[0].title, "gmail is installed");
    }

    #[test]
    fn long_plugin_errors_are_shortened_to_one_line() {
        assert_eq!(shorten("a\n  b"), "a b");
        let long = "x".repeat(300);
        assert_eq!(shorten(&long).chars().count(), 200);
    }

    fn knowledge_base(status: KnowledgeBaseStatus) -> KnowledgeBase {
        KnowledgeBase {
            id: "kb1".into(),
            name: "Menu and prices".into(),
            description: String::new(),
            settings: KnowledgeSettings::with_embedding(EmbeddingChoice::Local),
            status,
            sync_progress: None,
            source_count: 1,
            file_count: 3,
            website_count: 1,
            passage_count: 10,
            needs_reindex: false,
            storage_bytes: 0,
            used_by: Vec::new(),
            last_synced_at: None,
            created_at: String::new(),
            updated_at: String::new(),
        }
    }

    #[test]
    fn a_knowledge_base_that_finished_reading_is_told_by_how_it_ended() {
        let fixture = fixture();
        let passed = Arc::new(Passed::<KnowledgeEvent>::default());
        let sink = NotifyingKnowledgeSink::new(passed, fixture.center.clone(), fixture.db.clone());
        sink.send(KnowledgeEvent::SyncStarted { knowledge_base_id: "kb1".into() });
        sink.send(KnowledgeEvent::SyncFinished {
            knowledge_base_id: "kb1".into(),
            knowledge_base: knowledge_base(KnowledgeBaseStatus::Syncing),
        });
        assert!(titles(&fixture).is_empty());
        sink.send(KnowledgeEvent::SyncFinished {
            knowledge_base_id: "kb1".into(),
            knowledge_base: knowledge_base(KnowledgeBaseStatus::NeedsAttention),
        });
        sink.send(KnowledgeEvent::SyncFinished {
            knowledge_base_id: "kb1".into(),
            knowledge_base: knowledge_base(KnowledgeBaseStatus::UpToDate),
        });
        let notifications = fixture.center.list(false, 20).unwrap();
        assert_eq!(notifications.len(), 1, "the later result replaced the unread earlier one");
        assert_eq!(notifications[0].title, "Menu and prices is ready to use");
        assert_eq!(notifications[0].body, "4 documents are indexed.");
        assert_eq!(notifications[0].target, NotificationTarget::Knowledge { knowledge_base_id: "kb1".into() });
    }

    #[test]
    fn a_teammates_changes_are_one_row_per_agent_and_a_local_reload_says_nothing() {
        let fixture = fixture();
        let passed = Arc::new(Passed::<()>::default());
        let events = NotifyingCollabEvents::new(passed.clone(), fixture.center.clone(), fixture.db.clone());
        events.changed(&fixture.agent_id, None);
        assert!(titles(&fixture).is_empty());
        events.changed(&fixture.agent_id, Some("Ayu"));
        events.changed(&fixture.agent_id, Some("Budi"));
        events.changed(&fixture.agent_id, Some(""));
        let notifications = fixture.center.list(false, 20).unwrap();
        assert_eq!(notifications.len(), 1);
        assert_eq!(notifications[0].title, "Someone on your team changed Catering assistant");
        assert_eq!(*passed.count.lock().unwrap(), 4, "every change still reaches the window");
        assert!(fixture.outside.shown.lock().unwrap().is_empty(), "teammates' changes stay in the bell by default");
        events.agent(&fixture.agent_id);
    }

    #[test]
    fn a_named_teammate_is_named() {
        let fixture = fixture();
        let draft = teammate_changed_draft(&fixture.db, &fixture.agent_id, " Ayu ");
        assert_eq!(draft.title, "Ayu changed Catering assistant");
    }

    fn balance(credits: i64, low: bool) -> CreditBalance {
        CreditBalance { credits, low, can_top_up: true, is_team_wallet: false, can_use: true, trial_status: None }
    }

    #[test]
    fn credit_is_told_once_per_episode() {
        let fixture = fixture();
        let note = |credits, low| note_credit_balance(&fixture.center, &fixture.db, &balance(credits, low));
        assert!(!note(500_000, false), "a fine balance says nothing");
        assert!(note(12_500, true), "low is news");
        assert!(!note(12_000, true), "still low is not");
        fixture.center.mark_all_read().unwrap();
        assert!(!note(11_000, true), "not even after it was read");
        assert!(note(0, true), "empty is news");
        assert!(!note(10, true), "a rise from empty to low is not");
        assert!(!note(900_000, false), "a top-up resets quietly");
        assert!(note(8_000, true), "and the next low is news again");
        let shown = fixture.center.list(false, 20).unwrap();
        assert_eq!(shown.len(), 2, "the second low replaced the unread \"empty\" row");
        assert_eq!(shown[1].body, "Rp 12,500 left. Top up so your agents keep running.");
        assert_eq!(shown[0].body, "Rp 8,000 left. Top up so your agents keep running.");
        assert_eq!(shown[0].target, NotificationTarget::Models);
        assert_eq!(fixture.outside.shown.lock().unwrap().len(), 2, "credit reaches outside by default, once per row");
    }

    #[test]
    fn credit_amounts_use_the_language_grouping() {
        use crate::desktop::ui_language::{UiLanguage, UiStrings};
        assert_eq!(UiStrings::new(UiLanguage::Id).format_credits(1_250_000), "Rp 1.250.000");
        assert_eq!(UiStrings::new(UiLanguage::En).format_credits(999), "Rp 999");
    }

    #[test]
    fn an_update_is_told_once_per_version_and_stage_while_unread() {
        let fixture = fixture();
        publish_update_notice(&fixture.center, &fixture.db, "0.5.0", false).unwrap();
        publish_update_notice(&fixture.center, &fixture.db, "0.5.0", false).unwrap();
        publish_update_notice(&fixture.center, &fixture.db, "0.5.0", true).unwrap();
        assert_eq!(titles(&fixture), ["graphrt 0.5.0 is ready", "graphrt 0.5.0 is available"]);
    }
}
