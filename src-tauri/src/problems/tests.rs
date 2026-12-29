use std::sync::{Arc, Mutex};
use std::time::Duration;

use graphrt_llm::mock::MockModel;
use graphrt_llm::{ChatModel, ModelRegistry};
use serde_json::{json, Value as Json};

use super::models::{FailedRunReport, FailedRunStepState, ProblemActionKind, ProblemKind};
use super::*;
use crate::credentials::ModelProvider;
use crate::engine::{ModelRegistrySource, RunEventPayload, RunEventSink, RunManager};
use crate::error::AppError;
use crate::plugins::models::{PluginConfigStatus, PluginPermissions};
use crate::storage::models::{AgentKind, MissedRunPolicy, NewAgent, NewTrigger};

const SIMPLE_ANSWER: &str = include_str!("../../fixtures/flows/simple_answer.yaml");

const SECRET_FLOW: &str = r#"
version: "1"
name: weather
env:
  - { name: WEATHER_TOKEN, type: secret }
  - { name: CITY, type: string, value: Jakarta }
graph:
  nodes:
    - { id: start, type: start }
    - id: write
      type: llm
      model: { provider: anthropic, name: claude-test }
      prompt_template:
        - { role: user, text: "Weather" }
    - { id: end, type: end, outputs: [] }
  edges:
    - { source: start, target: write }
    - { source: write, target: end }
"#;

const PLUGIN_FLOW: &str = r#"
version: "1"
name: leads
graph:
  nodes:
    - { id: start, type: start }
    - { id: search, type: maps-browser.search_places, title: Search Google Maps }
    - { id: send, type: whatsapp-api.send_text, title: Send on WhatsApp }
    - { id: end, type: end, outputs: [] }
  edges:
    - { source: start, target: search }
    - { source: search, target: send }
    - { source: send, target: end }
"#;

/// Events of a run of `simple_answer.yaml` whose model step timed out after retries.
fn timed_out_events() -> Vec<Json> {
    vec![
        json!({"type": "run_started", "run_id": "r", "resumed": false}),
        json!({"type": "node_started", "node_id": "start", "kind": "start", "title": "", "exec_id": "1", "attempt": 1}),
        json!({"type": "node_succeeded", "node_id": "start", "exec_id": "1", "outputs": {"question": "Why?", "note": null}}),
        json!({"type": "node_started", "node_id": "answer_question", "kind": "llm", "title": "Answer the question", "exec_id": "2", "attempt": 1}),
        json!({"type": "node_retry", "node_id": "answer_question", "exec_id": "2", "attempt": 1, "error": "timed out", "delay_ms": 500}),
        json!({"type": "node_retry", "node_id": "answer_question", "exec_id": "2", "attempt": 2, "error": "timed out", "delay_ms": 1000}),
        json!({"type": "node_failed", "node_id": "answer_question", "exec_id": "2", "error": "node timed out after 120000ms", "error_type": "timeout", "handled": false, "elapsed_ms": 5}),
        json!({"type": "run_failed", "error": "node answer_question failed: node timed out after 120000ms", "error_type": "timeout", "elapsed_ms": 6}),
    ]
}

struct Fixture {
    db: Database,
    credentials: CredentialStore,
    plugins: Vec<InstalledPlugin>,
    browser_status: BrowserRuntimeStatus,
    plugin_runtime_status: BrowserRuntimeStatus,
}

impl Fixture {
    fn new() -> Self {
        let credentials = CredentialStore::in_memory();
        credentials.set_api_key(ModelProvider::Openai, "sk-test").unwrap();
        Self {
            db: Database::open_in_memory().unwrap(),
            credentials,
            plugins: Vec::new(),
            browser_status: BrowserRuntimeStatus::Installed,
            plugin_runtime_status: BrowserRuntimeStatus::Installed,
        }
    }

    fn agent(&self, name: &str, flow_yaml: &str) -> Agent {
        let agent = self
            .db
            .create_agent(NewAgent {
                name: name.into(),
                kind: AgentKind::Task,
                description: "test".into(),
                flow_yaml: flow_yaml.into(),
            })
            .unwrap();
        self.db.set_agent_status(&agent.id, AgentStatus::Active).unwrap()
    }

    fn finished_run(&self, agent: &Agent, trigger: RunTrigger, status: RunStatus, events: &[Json]) -> Run {
        let run = self.db.insert_run(&agent.id, agent.current_version, trigger).unwrap();
        for event in events {
            self.db.append_run_event(&run.id, event).unwrap();
        }
        let error =
            (status == RunStatus::Failed).then_some("node answer_question failed: node timed out after 120000ms");
        self.db.finish_run(&run.id, status, None, error).unwrap();
        self.db.get_run(&run.id).unwrap()
    }

    fn problems(&self) -> Vec<Problem> {
        let sources = ProblemSources {
            db: &self.db,
            credentials: &self.credentials,
            plugins: &self.plugins,
            browser_status: self.browser_status,
            plugin_runtime_status: self.plugin_runtime_status,
        };
        collect_problems(&sources).unwrap()
    }

    fn problems_of(&self, kind: ProblemKind) -> Vec<Problem> {
        self.problems().into_iter().filter(|problem| problem.kind == kind).collect()
    }
}

/// A secret setting with no label, as an undeclared setting is listed.
fn setting_status(name: &str, configured: bool, optional: bool) -> PluginConfigStatus {
    PluginConfigStatus {
        name: name.into(),
        configured,
        optional,
        label: None,
        help: None,
        kind: crate::plugins::models::SettingKind::Secret,
        default_value: None,
        multiple: false,
        value: None,
    }
}

fn installed_plugin(name: &str) -> InstalledPlugin {
    InstalledPlugin {
        name: name.into(),
        display_name: crate::plugins::display_name::humanize_plugin_name(name),
        version: "1.0.0".into(),
        description: String::new(),
        permissions: PluginPermissions::default(),
        trusted: true,
        needs_browser: false,
        needs_node_runtime: true,
        nodes: Vec::new(),
        tools: Vec::new(),
        tool_approvals: Vec::new(),
        config: Vec::new(),
        turned_off_for_safety: false,
        load_error: None,
        warnings: Vec::new(),
        readme_url: None,
        icon_url: None,
        source: Default::default(),
        publisher: None,
        repository_url: None,
        local_path: None,
        mcp_server: None,
    }
}

fn action_kinds(problem: &Problem) -> Vec<ProblemActionKind> {
    problem.actions.iter().map(|action| action.kind).collect()
}

#[test]
fn nothing_wrong_means_no_problems() {
    let fixture = Fixture::new();
    let agent = fixture.agent("Answers", SIMPLE_ANSWER);
    fixture.finished_run(&agent, RunTrigger::Manual, RunStatus::Succeeded, &[]);
    assert!(fixture.problems().is_empty());
}

#[test]
fn latest_failed_run_is_explained_with_retry() {
    let fixture = Fixture::new();
    let agent = fixture.agent("Answers", SIMPLE_ANSWER);
    let run = fixture.finished_run(&agent, RunTrigger::Schedule, RunStatus::Failed, &timed_out_events());

    let problems = fixture.problems_of(ProblemKind::FailedRun);
    assert_eq!(problems.len(), 1);
    let problem = &problems[0];
    assert_eq!(problem.title, "A step kept timing out");
    assert!(problem.detail.contains("Answer the question took too long"), "{}", problem.detail);
    assert_eq!(problem.run_id.as_deref(), Some(run.id.as_str()));
    assert_eq!(problem.agent_name.as_deref(), Some("Answers"));
    assert_eq!(action_kinds(problem), [ProblemActionKind::OpenRun, ProblemActionKind::RetryRun]);
}

#[test]
fn only_the_latest_non_test_run_counts() {
    let fixture = Fixture::new();
    let agent = fixture.agent("Answers", SIMPLE_ANSWER);
    fixture.finished_run(&agent, RunTrigger::Manual, RunStatus::Failed, &timed_out_events());
    fixture.finished_run(&agent, RunTrigger::Manual, RunStatus::Succeeded, &[]);
    fixture.finished_run(&agent, RunTrigger::Test, RunStatus::Failed, &timed_out_events());
    assert!(fixture.problems_of(ProblemKind::FailedRun).is_empty());
}

#[test]
fn failed_run_report_lists_steps_and_graphrt_error() {
    let fixture = Fixture::new();
    let agent = fixture.agent("Answers", SIMPLE_ANSWER);
    let run = fixture.finished_run(&agent, RunTrigger::Manual, RunStatus::Failed, &timed_out_events());

    let report = failed_run_report(&fixture.db, &run.id).unwrap();
    assert_eq!(report.agent_name, "Answers");
    assert_eq!(report.failed_step_id.as_deref(), Some("answer_question"));
    let states: Vec<(&str, FailedRunStepState)> =
        report.steps.iter().map(|step| (step.id.as_str(), step.state)).collect();
    assert_eq!(states, [("answer_question", FailedRunStepState::Failed), ("reply", FailedRunStepState::Pending)]);
    assert_eq!(report.steps[0].note.as_deref(), Some("Failed after 3 tries"));
    assert!(report.technical_details.contains("node: answer_question (llm)"));
    assert!(report.technical_details.contains("error: timeout · node timed out after 120000ms"));
    assert!(report.technical_details.contains("resume: not possible"));
    assert!(report.retry.can_retry);
    assert_eq!(report.fix_action.map(|action| action.kind), Some(ProblemActionKind::OpenBuilder));
}

#[test]
fn a_plugin_that_cannot_start_without_the_runtime_offers_to_install_it() {
    let fixture = Fixture::new();
    let agent = fixture.agent("Answers", SIMPLE_ANSWER);
    let run = fixture.db.insert_run(&agent.id, 1, RunTrigger::Manual).unwrap();
    let error = "plugin call failed: cannot run `/Users/me/Library/Application Support/com.graphrt.desktop/runtime/node-22.23.5/node`: No such file or directory (os error 2)";
    fixture.db.finish_run(&run.id, RunStatus::Failed, None, Some(error)).unwrap();
    let report = failed_run_report(&fixture.db, &run.id).unwrap();
    assert_eq!(report.title, "The plugin runtime is not installed");
    assert_eq!(report.fix_action.map(|action| action.kind), Some(ProblemActionKind::InstallPluginRuntime));

    let windows = fixture.db.insert_run(&agent.id, 1, RunTrigger::Manual).unwrap();
    let windows_error =
        r"cannot run `C:\Users\me\AppData\Roaming\com.graphrt.desktop\runtime\node-22.23.5\node.exe`: not found";
    fixture.db.finish_run(&windows.id, RunStatus::Failed, None, Some(windows_error)).unwrap();
    assert_eq!(failed_run_report(&fixture.db, &windows.id).unwrap().title, "The plugin runtime is not installed");
}

#[test]
fn signed_out_and_interrupted_runs_get_their_own_explanation() {
    let fixture = Fixture::new();
    let agent = fixture.agent("Answers", SIMPLE_ANSWER);
    let run = fixture.db.insert_run(&agent.id, 1, RunTrigger::Manual).unwrap();
    fixture.db.finish_run(&run.id, RunStatus::Failed, None, Some("HTTP 401: invalid_grant")).unwrap();
    let report = failed_run_report(&fixture.db, &run.id).unwrap();
    assert_eq!(report.title, "A connected account was signed out");
    assert_eq!(report.fix_action.map(|action| action.kind), Some(ProblemActionKind::OpenConnections));

    let interrupted = fixture.db.insert_run(&agent.id, 1, RunTrigger::Manual).unwrap();
    let started =
        json!({"type": "node_started", "node_id": "answer_question", "kind": "llm", "title": "Answer the question"});
    fixture.db.append_run_event(&interrupted.id, &started).unwrap();
    fixture.db.fail_interrupted_runs().unwrap();
    let report = failed_run_report(&fixture.db, &interrupted.id).unwrap();
    assert_eq!(report.title, "The app closed during this run");
    assert_eq!(report.failed_step_id.as_deref(), Some("answer_question"));

    let cut_off = fixture.db.insert_run(&agent.id, 1, RunTrigger::Manual).unwrap();
    fixture.db.append_run_event(&cut_off.id, &started).unwrap();
    fixture.db.fail_interrupted_runs_with(Some(1024)).unwrap();
    let report = failed_run_report(&fixture.db, &cut_off.id).unwrap();
    assert_eq!(report.title, "The run stopped because the team's memory is full");
    assert!(report.explanation.contains("1024 MB"), "{}", report.explanation);
    assert_eq!(report.failed_step_id.as_deref(), Some("answer_question"));
}

/// A failed run whose plugin step `search` failed with `error_type`.
fn plugin_step_failure(fixture: &Fixture, agent: &Agent, error_type: &str, error: &str) -> FailedRunReport {
    let run = fixture.db.insert_run(&agent.id, 1, RunTrigger::Manual).unwrap();
    for event in [
        json!({"type": "run_started", "run_id": "r", "resumed": false}),
        json!({"type": "node_started", "node_id": "search", "kind": "maps-browser.search_places", "title": "Search Google Maps", "exec_id": "1", "attempt": 1}),
        json!({"type": "node_failed", "node_id": "search", "exec_id": "1", "error": error, "error_type": error_type, "handled": false, "elapsed_ms": 5}),
        json!({"type": "run_failed", "error": format!("node search failed: {error}"), "error_type": error_type, "elapsed_ms": 6}),
    ] {
        fixture.db.append_run_event(&run.id, &event).unwrap();
    }
    fixture.db.finish_run(&run.id, RunStatus::Failed, None, Some(error)).unwrap();
    failed_run_report(&fixture.db, &run.id).unwrap()
}

#[test]
fn plugin_error_kinds_get_their_own_explanation_and_keep_the_plugins_message() {
    let fixture = Fixture::new();
    let agent = fixture.agent("Leads", PLUGIN_FLOW);

    let setup = plugin_step_failure(&fixture, &agent, "setup_required", "MAPS_BROWSER_PROFILE is not set");
    assert_eq!(setup.title, "A plugin is not fully set up yet");
    assert_eq!(setup.fix_action.map(|action| action.kind), Some(ProblemActionKind::OpenPlugins));
    assert!(setup.explanation.contains("MAPS_BROWSER_PROFILE is not set"), "{}", setup.explanation);

    let missing = plugin_step_failure(&fixture, &agent, "not_found", "the file is outside the allowed folders");
    assert_eq!(missing.title, "A plugin could not find or may not use what the step asked for");

    let refused = plugin_step_failure(&fixture, &agent, "auth_error", "the API key was rejected");
    assert_eq!(refused.title, "A connected account was signed out");

    let busy = plugin_step_failure(&fixture, &agent, "rate_limited", "slow down");
    assert_eq!(busy.title, "A service got too many requests");

    // The plugin says the linked session ended: the sign-in advice, whatever the message says.
    let logged_out = plugin_step_failure(&fixture, &agent, "session_logged_out", "WhatsApp Web session ended");
    assert_eq!(logged_out.title, "A connected account was signed out");
    assert_eq!(logged_out.fix_action.map(|action| action.kind), Some(ProblemActionKind::OpenConnections));

    // The model provider says the account has no credit: point at the key and credit in Connections.
    let no_credit = plugin_step_failure(&fixture, &agent, "model_quota", "quota exhausted: billing");
    assert_eq!(no_credit.title, "The AI model did not answer");
    assert_eq!(no_credit.fix_action.map(|action| action.kind), Some(ProblemActionKind::OpenConnections));
}

#[test]
fn missing_provider_key_and_secret_are_reported_for_active_agents_only() {
    let fixture = Fixture::new();
    fixture.agent("Weather", SECRET_FLOW);
    fixture
        .db
        .create_agent(NewAgent {
            name: "Draft".into(),
            kind: AgentKind::Task,
            description: String::new(),
            flow_yaml: SECRET_FLOW.into(),
        })
        .unwrap();

    let problems = fixture.problems_of(ProblemKind::MissingCredentials);
    assert_eq!(problems.len(), 1, "drafts are left out");
    assert_eq!(problems[0].title, "Weather is missing a connection");
    assert!(problems[0].detail.contains("Anthropic key, WEATHER_TOKEN"), "{}", problems[0].detail);
    assert!(!problems[0].detail.contains("CITY"), "values with a default are not required");
    assert_eq!(action_kinds(&problems[0]), [ProblemActionKind::OpenConnections]);

    fixture.credentials.set_api_key(ModelProvider::Anthropic, "sk-ant").unwrap();
    fixture.credentials.set_workflow_secret("WEATHER_TOKEN", "token").unwrap();
    assert!(fixture.problems_of(ProblemKind::MissingCredentials).is_empty());
}

#[test]
fn plugins_missing_not_loaded_or_untrusted_are_reported() {
    let mut fixture = Fixture::new();
    fixture.agent("Maps leads", PLUGIN_FLOW);
    let problems = fixture.problems_of(ProblemKind::PluginMissing);
    assert_eq!(problems.len(), 2);
    assert_eq!(problems[0].title, "The Maps Browser plugin is not installed");
    assert_eq!(action_kinds(&problems[0]), [ProblemActionKind::OpenPlugins]);

    let mut broken = installed_plugin("maps-browser");
    broken.load_error = Some("manifest is missing `nodes`".into());
    let mut untrusted = installed_plugin("whatsapp-api");
    untrusted.trusted = false;
    let mut unused_broken = installed_plugin("x-api");
    unused_broken.load_error = Some("could not start node".into());
    fixture.plugins = vec![broken, untrusted, unused_broken];

    let problems = fixture.problems();
    let kinds: Vec<(ProblemKind, &str)> =
        problems.iter().map(|problem| (problem.kind, problem.title.as_str())).collect();
    assert!(kinds.contains(&(ProblemKind::PluginNotLoaded, "The Maps Browser plugin could not start")));
    assert!(kinds.contains(&(ProblemKind::PluginNotLoaded, "The X API plugin could not start")));
    assert!(kinds.contains(&(ProblemKind::PluginUntrusted, "The WhatsApp API plugin is not trusted yet")));
    assert!(!kinds.iter().any(|(kind, _)| *kind == ProblemKind::PluginMissing));
    let not_loaded = problems.iter().find(|problem| problem.id == "plugin_not_loaded:maps-browser").unwrap();
    assert!(not_loaded.detail.contains("Maps leads cannot run"));
}

#[test]
fn unset_plugin_settings_are_missing_credentials() {
    let mut fixture = Fixture::new();
    fixture.agent("Maps leads", PLUGIN_FLOW);
    let mut whatsapp = installed_plugin("whatsapp-api");
    whatsapp.config = vec![
        setting_status("WHATSAPP_TOKEN", false, false),
        setting_status("WHATSAPP_PHONE_ID", true, false),
        setting_status("WHATSAPP_GRAPH_VERSION", false, true),
    ];
    fixture.plugins = vec![installed_plugin("maps-browser"), whatsapp];

    let problems = fixture.problems_of(ProblemKind::MissingCredentials);
    assert_eq!(problems.len(), 1);
    assert!(problems[0].detail.contains("WhatsApp API setting WHATSAPP_TOKEN"));
    assert!(!problems[0].detail.contains("WHATSAPP_PHONE_ID"));
    // Optional tuning settings have defaults, so leaving them unset is not a problem.
    assert!(!problems[0].detail.contains("WHATSAPP_GRAPH_VERSION"));
    assert_eq!(action_kinds(&problems[0]), [ProblemActionKind::OpenPlugins]);
}

#[test]
fn plugins_need_the_plugin_runtime_once_it_is_missing() {
    let mut fixture = Fixture::new();
    fixture.agent("Maps leads", PLUGIN_FLOW);
    fixture.plugins = vec![installed_plugin("maps-browser")];
    assert!(fixture.problems_of(ProblemKind::PluginRuntimeMissing).is_empty(), "installed");

    fixture.plugin_runtime_status = BrowserRuntimeStatus::NotInstalled;
    let problems = fixture.problems_of(ProblemKind::PluginRuntimeMissing);
    assert_eq!(problems.len(), 1);
    assert!(problems[0].detail.contains("Maps leads"), "{}", problems[0].detail);
    assert_eq!(action_kinds(&problems[0]), [ProblemActionKind::InstallPluginRuntime, ProblemActionKind::OpenPlugins]);

    fixture.plugin_runtime_status = BrowserRuntimeStatus::Installing;
    assert!(fixture.problems_of(ProblemKind::PluginRuntimeMissing).is_empty(), "being installed");
    fixture.plugin_runtime_status = BrowserRuntimeStatus::NotInstalled;
    fixture.plugins[0].needs_node_runtime = false;
    assert!(fixture.problems_of(ProblemKind::PluginRuntimeMissing).is_empty(), "not a Node plugin");
}

#[test]
fn browser_plugins_need_the_browser_runtime() {
    let mut fixture = Fixture::new();
    fixture.agent("Maps leads", PLUGIN_FLOW);
    let mut maps = installed_plugin("maps-browser");
    maps.needs_browser = true;
    fixture.plugins = vec![maps, installed_plugin("whatsapp-api")];
    assert!(fixture.problems_of(ProblemKind::BrowserMissing).is_empty(), "installed");

    fixture.browser_status = BrowserRuntimeStatus::NotInstalled;
    let problems = fixture.problems_of(ProblemKind::BrowserMissing);
    assert_eq!(problems.len(), 1);
    assert!(problems[0].detail.starts_with("Maps leads open web pages"));
    assert_eq!(action_kinds(&problems[0]), [ProblemActionKind::InstallBrowser, ProblemActionKind::OpenPlugins]);
}

fn schedule(fixture: &Fixture, agent: &Agent, cron_expression: &str) -> Trigger {
    let new_trigger = NewTrigger {
        agent_id: agent.id.clone(),
        cron_expression: cron_expression.into(),
        timezone: "Asia/Jakarta".into(),
        missed_run_policy: MissedRunPolicy::RunOnce,
        inputs: json!({"question": "From the schedule"}),
    };
    fixture.db.create_trigger(new_trigger, None).unwrap()
}

#[test]
fn unreadable_schedules_are_reported() {
    let fixture = Fixture::new();
    let agent = fixture.agent("Answers", SIMPLE_ANSWER);
    let trigger = schedule(&fixture, &agent, "every morning");
    let problems = fixture.problems_of(ProblemKind::ScheduleInvalid);
    assert_eq!(problems.len(), 1);
    assert_eq!(problems[0].id, format!("schedule_invalid:{}", trigger.id));
    assert_eq!(problems[0].title, "The schedule of Answers cannot be read");
    assert_eq!(action_kinds(&problems[0]), [ProblemActionKind::OpenSchedule]);

    fixture.db.set_trigger_enabled(&trigger.id, false, None).unwrap();
    assert!(fixture.problems_of(ProblemKind::ScheduleInvalid).is_empty(), "disabled schedules never run");
}

#[test]
fn schedules_whose_last_three_runs_failed_are_reported() {
    let fixture = Fixture::new();
    let agent = fixture.agent("Answers", SIMPLE_ANSWER);
    schedule(&fixture, &agent, "0 0 9 * * *");
    for _ in 0..2 {
        fixture.finished_run(&agent, RunTrigger::Schedule, RunStatus::Failed, &[]);
    }
    assert!(fixture.problems_of(ProblemKind::ScheduleFailing).is_empty(), "two failures are not a pattern yet");

    fixture.finished_run(&agent, RunTrigger::Schedule, RunStatus::Failed, &[]);
    let problems = fixture.problems_of(ProblemKind::ScheduleFailing);
    assert_eq!(problems.len(), 1);
    assert_eq!(problems[0].title, "Answers keeps failing on schedule");
}

#[test]
fn retry_inputs_come_from_the_start_step() {
    let fixture = Fixture::new();
    let agent = fixture.agent("Answers", SIMPLE_ANSWER);
    let run = fixture.finished_run(&agent, RunTrigger::Manual, RunStatus::Failed, &timed_out_events());
    assert_eq!(retry::inputs_for_retry(&fixture.db, &run).unwrap(), json!({"question": "Why?"}));
}

#[test]
fn retry_inputs_fall_back_to_the_schedule_then_refuse() {
    let fixture = Fixture::new();
    let agent = fixture.agent("Answers", SIMPLE_ANSWER);
    let manual = fixture.finished_run(&agent, RunTrigger::Manual, RunStatus::Failed, &[]);
    let error = retry::inputs_for_retry(&fixture.db, &manual).unwrap_err();
    assert!(matches!(&error, AppError::InvalidInput(message) if message.contains("no longer stored")));
    let report = failed_run_report(&fixture.db, &manual.id).unwrap();
    assert!(!report.retry.can_retry);
    assert!(report.retry.reason.unwrap().starts_with("the details this run started with"));

    schedule(&fixture, &agent, "0 0 9 * * *");
    let scheduled = fixture.finished_run(&agent, RunTrigger::Schedule, RunStatus::Failed, &[]);
    assert_eq!(retry::inputs_for_retry(&fixture.db, &scheduled).unwrap(), json!({"question": "From the schedule"}));
}

#[test]
fn retry_without_required_inputs_uses_none_and_open_runs_are_refused() {
    let fixture = Fixture::new();
    let agent = fixture.agent("Weather", SECRET_FLOW);
    let run = fixture.finished_run(&agent, RunTrigger::Manual, RunStatus::Failed, &[]);
    assert_eq!(retry::inputs_for_retry(&fixture.db, &run).unwrap(), json!({}));

    let running = fixture.db.insert_run(&agent.id, 1, RunTrigger::Manual).unwrap();
    assert!(matches!(retry::inputs_for_retry(&fixture.db, &running), Err(AppError::InvalidInput(_))));
}

#[derive(Debug, Default)]
struct CollectingSink {
    payloads: Mutex<Vec<RunEventPayload>>,
}

impl RunEventSink for CollectingSink {
    fn send(&self, payload: RunEventPayload) {
        self.payloads.lock().unwrap().push(payload);
    }
}

#[derive(Debug)]
struct FixedModelSource {
    model: Arc<dyn ChatModel>,
}

impl ModelRegistrySource for FixedModelSource {
    fn build_registry(&self, _credentials: &CredentialStore, _db: &Database) -> AppResult<ModelRegistry> {
        Ok(ModelRegistry::new().with("openai", self.model.clone()))
    }
}

async fn wait_until_finished(db: &Database, run_id: &str) -> Run {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        let run = db.get_run(run_id).unwrap();
        if !matches!(run.status, RunStatus::Running | RunStatus::Paused) {
            return run;
        }
        assert!(tokio::time::Instant::now() < deadline, "run {run_id} never finished");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::test]
async fn retry_starts_a_new_run_with_the_same_inputs() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let credentials = Arc::new(CredentialStore::in_memory());
    credentials.set_api_key(ModelProvider::Openai, "sk-test").unwrap();
    let model = Arc::new(MockModel::new(vec![MockModel::text("First."), MockModel::text("Second.")]));
    let runs = RunManager::new(db.clone(), credentials, Arc::new(CollectingSink::default()))
        .with_model_registry_source(Arc::new(FixedModelSource { model }));
    let agent = db
        .create_agent(NewAgent {
            name: "Answers".into(),
            kind: AgentKind::Task,
            description: "test".into(),
            flow_yaml: SIMPLE_ANSWER.into(),
        })
        .unwrap();
    let first = runs.start_run(&agent.id, RunTrigger::Schedule, json!({"question": "What is Rust?"})).await.unwrap();
    wait_until_finished(&db, &first.id).await;

    let retried = retry::retry_run(&db, &runs, &first.id).await.unwrap();
    assert_ne!(retried.id, first.id);
    assert_eq!(retried.trigger, RunTrigger::Manual);
    let finished = wait_until_finished(&db, &retried.id).await;
    assert_eq!(finished.status, RunStatus::Succeeded);
    assert_eq!(retry::inputs_for_retry(&db, &finished).unwrap(), json!({"question": "What is Rust?"}));
}

/// Item 378: an agent the builder's check could not make run to the end is in the list, with the step and what it said and
/// a way to the builder; the next change of the agent takes it off.
#[test]
fn an_agent_the_builders_check_could_not_make_run_is_listed_until_it_changes() {
    let fixture = Fixture::new();
    let agent = fixture.agent("Inbox sorter", SIMPLE_ANSWER);
    assert!(fixture.problems_of(ProblemKind::BuildNotReady).is_empty());
    crate::agent_builder::readiness::mark(
        &fixture.db,
        &agent.id,
        agent.current_version,
        "step `mask_subject` failed: `detect` knows email, phone; not: credit_card",
    )
    .unwrap();
    let problems = fixture.problems_of(ProblemKind::BuildNotReady);
    assert_eq!(problems.len(), 1);
    let problem = &problems[0];
    assert_eq!(problem.title, "Inbox sorter stops when it is tried on the example files");
    assert!(problem.detail.contains("not: credit_card"), "{}", problem.detail);
    assert!(problem.needs_attention);
    assert_eq!(action_kinds(problem), [ProblemActionKind::OpenBuilder]);
    assert_eq!(problem.agent_id.as_deref(), Some(agent.id.as_str()));

    fixture.db.update_agent_flow(&agent.id, &format!("{SIMPLE_ANSWER}\n# changed"), "changed").unwrap();
    assert!(fixture.problems_of(ProblemKind::BuildNotReady).is_empty());
}

/// A run that stopped because the vendor shut the step's model down (as `engine::driver` stores it).
fn closed_model_events(container: bool) -> Vec<Json> {
    let closed =
        json!({"provider": "openai", "model": "gpt-4o-mini", "closes": "2027-01-14", "replacement": "gpt-5.4-mini"});
    let error = "OpenAI shut down the model gpt-4o-mini on 14 January 2027, so this step can no longer run.";
    let mut events = vec![
        json!({"type": "run_started"}),
        json!({"type": "node_started", "node_id": "answer_question", "kind": "llm", "title": "Answer the question"}),
        json!({"type": "node_failed", "node_id": "answer_question", "error": error, "error_type": "model_closed", "closed_model": closed, "handled": false}),
    ];
    if container {
        events.push(json!({"type": "node_failed", "node_id": "each", "error": format!("iteration item 0 failed: {error}"), "error_type": "model_closed", "closed_model": closed, "handled": false}));
    }
    events.push(json!({"type": "run_failed", "error": error, "error_type": "model_closed", "closed_model": closed}));
    events
}

#[test]
fn a_shut_down_model_is_explained_with_the_replacement_in_both_languages_also_in_a_loop() {
    let fixture = Fixture::new();
    let agent = fixture.agent("Answers", SIMPLE_ANSWER);
    let run = fixture.finished_run(&agent, RunTrigger::Schedule, RunStatus::Failed, &closed_model_events(false));
    let report = failed_run_report(&fixture.db, &run.id).unwrap();
    assert_eq!(report.title, "OpenAI shut down gpt-4o-mini on 14 January 2027");
    assert!(report.explanation.contains("The app suggests gpt-5.4-mini"), "{}", report.explanation);
    assert_eq!(report.fix_steps[0], "Open the agent and switch its steps to gpt-5.4-mini with one click");

    crate::desktop::app_settings::AppSettings {
        language: Some(crate::desktop::ui_language::UiLanguage::Id),
        ..crate::desktop::app_settings::AppSettings::default()
    }
    .save(&fixture.db)
    .unwrap();
    let looped = fixture.finished_run(&agent, RunTrigger::Schedule, RunStatus::Failed, &closed_model_events(true));
    let report = failed_run_report(&fixture.db, &looped.id).unwrap();
    assert_eq!(report.title, "OpenAI sudah menutup gpt-4o-mini pada 14 Januari 2027");
    assert!(report.explanation.contains("Aplikasi menyarankan gpt-5.4-mini"), "{}", report.explanation);
    assert!(!report.explanation.contains("shut down the model"), "no English in Indonesian: {}", report.explanation);
}

/// The kind the app set from its list comes before the guesses from the text: `claude-3-haiku-20240307` holds a 403,
/// a backup's error holds the main model's timeout, and a step of a project workflow is fixed in its file.
#[test]
fn a_shut_down_model_comes_before_the_guesses_from_the_text() {
    let fixture = Fixture::new();
    let agent = fixture.agent("Answers", SIMPLE_ANSWER);
    let events = |closed: Json, error: &str| {
        vec![
            json!({"type": "run_started"}),
            json!({"type": "node_started", "node_id": "answer_question", "kind": "llm", "title": "Answer the question"}),
            json!({"type": "node_failed", "node_id": "answer_question", "error": error, "error_type": "model_closed", "closed_model": closed, "handled": false}),
            json!({"type": "run_failed", "error": error, "error_type": "model_closed", "closed_model": closed}),
        ]
    };
    let haiku = json!({"provider": "anthropic", "model": "claude-3-haiku-20240307", "closes": "2026-04-20", "replacement": "claude-haiku-5-5"});
    let run = fixture.finished_run(
        &agent,
        RunTrigger::Schedule,
        RunStatus::Failed,
        &events(haiku, "Anthropic shut down the model claude-3-haiku-20240307 on 20 April 2026."),
    );
    let report = failed_run_report(&fixture.db, &run.id).unwrap();
    assert_eq!(report.title, "Anthropic shut down claude-3-haiku-20240307 on 20 April 2026");
    let backup = json!({"provider": "openai", "model": "gpt-4o-mini", "closes": "2027-01-14", "replacement": "gpt-5.4-mini", "workflow": "store-total"});
    let run = fixture.finished_run(
        &agent,
        RunTrigger::Schedule,
        RunStatus::Failed,
        &events(backup, "after anthropic/claude-haiku-5-5 (upstream request timeout); openai/gpt-4o-mini: not found"),
    );
    let report = failed_run_report(&fixture.db, &run.id).unwrap();
    assert_eq!(report.title, "OpenAI shut down gpt-4o-mini on 14 January 2027");
    assert_eq!(report.fix_steps[0], "Change the model to gpt-5.4-mini in the file of the project workflow store-total");
}
