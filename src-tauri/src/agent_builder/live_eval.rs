//! Measures how often the builder makes a working agent with a real model.
//!
//! Not part of the normal test run (`#[ignore]`): it needs Ollama with the model pulled, or
//! with `GRAPHRT_EVAL_PROVIDER=openai` an `OPENAI_API_KEY`. It installs the `email` and
//! `currency-rates` plugins from the live catalog (network, Node.js).
//!
//! ```sh
//! GRAPHRT_EVAL_OLLAMA=http://127.0.0.1:11434 GRAPHRT_EVAL_MODEL=llama3.2 GRAPHRT_EVAL_ATTEMPTS=10 \
//!   cargo test --manifest-path src-tauri/Cargo.toml live_eval -- --ignored --nocapture
//! ```
//!
//! For every scenario it builds an agent `GRAPHRT_EVAL_ATTEMPTS` times (default 2), applies
//! the scenario's chat change if it has one, then runs the agent once with sample inputs,
//! approving every question. An attempt counts as working when the scenario's own check
//! passes ([`Scenario`]). Set `GRAPHRT_EVAL_REQUESTS=0,3` to use only some scenarios and
//! `GRAPHRT_EVAL_RUN=0` to skip the runs. `GRAPHRT_EVAL_FULL_DOCUMENT=1` builds on the
//! full-document path only (the number before the guided path existed).
//! `GRAPHRT_EVAL_PLUGIN_DIR` keeps the installed plugins between runs. `GRAPHRT_EVAL_PROVIDER=graphrt` measures
//! through the Graphrt router (`GRAPHRT_EVAL_ROUTER_URL`, `GRAPHRT_EVAL_ROUTER_TOKEN`) with a `x-graphrt-session` of its
//! own for each build and each change, as the app sends it, so the router's sticky tier is part of the measure.

use std::sync::Arc;
use std::time::{Duration, Instant};

use graphrt_llm::openai::{OpenAiConfig, OpenAiModel};
use serde_json::json;

use super::*;

mod advanced;
mod case_values;
mod check_replay;
mod config_split;
mod data_source;
mod experimental;
mod figures;
mod fixture_run;
mod language;
mod mock_email;
mod mock_pages;
mod mock_services;
mod rca_email;
mod rca_files;
mod rca_harness;
mod rca_owner;
mod rca_partial;
mod rca_replay;
mod rca_trials;
mod report;
mod report_files;
mod round27;
mod use_case_replay;
mod use_cases;

/// Writes what the trial runs of the builds since the last call did, one line each, for the report of a round: whether the
/// steps were run on the example files, and when they were not, why (`TRIAL ran`, `TRIAL skipped: <the sentence the person
/// got>`). Round 27 had the trial skipped in every build and the report did not say.
pub(super) fn print_trials(label: &str, paths: &[String]) -> Vec<crate::agent_builder::dry_run::TrialRecord> {
    let trials = crate::agent_builder::dry_run::take_records(paths);
    if trials.is_empty() {
        println!("TRIAL {label}: no trial run (the build had no example file to try)");
    }
    for trial in &trials {
        let installed = if trial.installed.is_empty() {
            String::new()
        } else {
            format!(" (installed {})", trial.installed.join(", "))
        };
        let reason = if trial.reason.is_empty() { String::new() } else { format!(": {}", trial.reason) };
        println!("TRIAL {label}: {}{reason}{installed}", trial.status);
    }
    trials
}

/// [`report::start_like_the_app`] for the tests of the trial run.
pub(super) fn start_like_the_app_for_tests(
    service: crate::plugins::PluginService,
) -> std::sync::Arc<crate::plugins::PluginService> {
    report::start_like_the_app(service)
}
use crate::engine::{RunEventPayload, RunEventSink, RunManager};
use crate::plugins::download::HttpsDownloader;
use crate::plugins::events::PluginEventSink;
use crate::plugins::models::PluginEvent;
use crate::plugins::{PluginService, PluginServiceConfig};
use crate::storage::models::{RunStatus, RunTrigger};

const NOTES: &str = "Our order of 20 lunch boxes arrived two hours late and cold. Rina will call the customer by \
                     Friday and Budi will refund the delivery fee.";
const ADDRESS: &str = "budi@example.test";
const ARTICLE: &str = "https://en.wikipedia.org/wiki/Nasi_goreng";

/// What must be true, besides a run that ends well, for an attempt to count as working.
#[derive(Clone, Copy, Default)]
struct Needs {
    /// The run asked the person at least once.
    asks_first: bool,
    /// The run reached this plugin step. A step that sends counts as reached when the
    /// question before it showed [`ADDRESS`]; the mail itself is not delivered (no account).
    plugin_step: Option<&'static str>,
    /// A schedule was saved for the agent, turned off.
    paused_schedule: bool,
}

/// One job a business user might type, and how to tell that the built agent does it.
struct Scenario {
    /// The kind of job, for the report.
    job: &'static str,
    description: &'static str,
    /// What the person types into a text input that is not an address, a link or a place.
    sample_text: &'static str,
    /// Words of which the output must contain at least one (lowercase), so that "I have
    /// no text to summarize" does not pass.
    expected_words: &'static [&'static str],
    needs: Needs,
    /// A change asked for in the builder chat before the run, and the words the output
    /// must then also contain one of.
    change: Option<(&'static str, &'static [&'static str])>,
    /// The kind the person picked on the New agent screen; `None` lets the builder infer it.
    kind: Option<AgentKind>,
}

const NO_NEEDS: Needs = Needs { asks_first: false, plugin_step: None, paused_schedule: false };

const SCENARIOS: &[Scenario] = &[
    Scenario {
        job: "lookup (data address)",
        description: "Look up the Wikipedia page summary for Jakarta and write a two sentence summary of it",
        sample_text: "Jakarta",
        expected_words: &["jakarta"],
        needs: NO_NEEDS,
        change: None,
        kind: None,
    },
    Scenario {
        job: "writing",
        description: "Write a polite reply to a customer complaint that I paste in",
        sample_text: NOTES,
        expected_words: &["apolog", "sorry", "maaf", "regret"],
        needs: NO_NEEDS,
        change: None,
        kind: None,
    },
    Scenario {
        job: "writing",
        description: "Translate the text I give into Indonesian and make it sound formal",
        sample_text: NOTES,
        expected_words: &["pesanan", "kami", "pelanggan", "terlambat"],
        needs: NO_NEEDS,
        change: None,
        kind: None,
    },
    Scenario {
        job: "writing",
        description: "Take my meeting notes and turn them into a list of action items with owners",
        sample_text: NOTES,
        expected_words: &["rina", "budi"],
        needs: NO_NEEDS,
        change: None,
        kind: None,
    },
    Scenario {
        job: "writing",
        description: "Write three Instagram caption ideas for a product I describe",
        sample_text: "Handmade leather wallet",
        expected_words: &["wallet", "leather", "dompet"],
        needs: NO_NEEDS,
        change: None,
        kind: None,
    },
    Scenario {
        job: "lookup (web page)",
        description: "Read the web page at a link I give and summarize it in three bullet points",
        sample_text: ARTICLE,
        expected_words: &["rice", "nasi"],
        needs: NO_NEEDS,
        change: None,
        kind: None,
    },
    Scenario {
        job: "send (email plugin)",
        description: "Write a short thank-you note to a customer and send it by email to the address I give",
        sample_text: "Budi, who ordered 20 lunch boxes",
        expected_words: &["thank"],
        needs: Needs { plugin_step: Some("email.send_email"), ..NO_NEEDS },
        change: None,
        kind: None,
    },
    Scenario {
        job: "send (email plugin)",
        description:
            "Ringkas catatan rapat yang saya tempel lalu kirim ringkasannya lewat email ke alamat yang saya isi",
        sample_text: NOTES,
        expected_words: &["rina", "budi"],
        needs: Needs { plugin_step: Some("email.send_email"), ..NO_NEEDS },
        change: None,
        kind: None,
    },
    Scenario {
        job: "approval",
        description: "Draft a reply to a customer complaint I paste and ask me to approve it before finishing",
        sample_text: NOTES,
        expected_words: &["apolog", "sorry", "maaf", "regret"],
        needs: Needs { asks_first: true, ..NO_NEEDS },
        change: None,
        kind: None,
    },
    Scenario {
        job: "schedule",
        description:
            "Every morning look up the Wikipedia page summary for Jakarta and write a one sentence note about the city",
        sample_text: "Jakarta",
        expected_words: &["jakarta"],
        needs: Needs { paused_schedule: true, ..NO_NEEDS },
        change: None,
        kind: None,
    },
    Scenario {
        job: "plugin that reads",
        description: "Get the latest US dollar to Indonesian rupiah exchange rate and write one sentence about it",
        sample_text: "USD",
        expected_words: &["rupiah", "idr"],
        needs: Needs { plugin_step: Some("currency-rates."), ..NO_NEEDS },
        change: None,
        kind: None,
    },
    Scenario {
        job: "change in the chat",
        description: "Write a polite reply to a customer complaint that I paste in",
        sample_text: NOTES,
        expected_words: &["maaf", "mohon", "kami", "pelanggan"],
        needs: NO_NEEDS,
        change: Some((
            "Write the reply in Indonesian and offer a 10% discount on the next order",
            &["10%", "10 %", "diskon"],
        )),
        kind: None,
    },
    Scenario {
        job: "change in the chat",
        description: "Look up the Wikipedia page summary for Jakarta and write a two sentence summary of it",
        sample_text: "Jakarta",
        expected_words: &["jakarta"],
        needs: Needs { asks_first: true, ..NO_NEEDS },
        change: Some(("Ask me to approve the summary before finishing", &["jakarta"])),
        kind: None,
    },
    Scenario {
        job: "chain",
        description: "First summarize the meeting notes I paste, then translate the summary into Indonesian",
        sample_text: NOTES,
        expected_words: &["pesanan", "terlambat", "pelanggan", "biaya"],
        needs: NO_NEEDS,
        change: None,
        kind: Some(AgentKind::Chain),
    },
    Scenario {
        job: "chain",
        description: "Draft a reply to a customer complaint I paste, then review the draft for a kind tone and give the final reply",
        sample_text: NOTES,
        expected_words: &["apolog", "sorry", "maaf", "regret"],
        needs: NO_NEEDS,
        change: None,
        kind: Some(AgentKind::Chain),
    },
];

const RUN_TIMEOUT: Duration = Duration::from_secs(420);

#[derive(Debug)]
struct QuietSink;

impl RunEventSink for QuietSink {
    fn send(&self, _payload: RunEventPayload) {}
}

impl PluginEventSink for QuietSink {
    fn send(&self, _event: PluginEvent) {}
}

fn env_or(name: &str, default: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| default.to_owned())
}

/// Address of the Ollama to measure with. Required, so a run never lands on an Ollama
/// someone else is using by default.
fn ollama_base_url() -> String {
    std::env::var("GRAPHRT_EVAL_OLLAMA").expect("set GRAPHRT_EVAL_OLLAMA, e.g. http://127.0.0.1:11500")
}

/// The Graphrt router to measure (`GRAPHRT_EVAL_PROVIDER=graphrt`).
fn router_url() -> String {
    std::env::var("GRAPHRT_EVAL_ROUTER_URL").expect("set GRAPHRT_EVAL_ROUTER_URL, e.g. https://router.example/v1")
}

/// Nothing listens here: with a cloud model, no step may reach a local Ollama.
const NO_OLLAMA: &str = "http://127.0.0.1:9";

/// The model to measure: a local Ollama model, or with `GRAPHRT_EVAL_PROVIDER=openai` an
/// OpenAI model whose key is read from `OPENAI_API_KEY` (kept in memory only).
struct EvalSetup {
    builder: BuilderModel,
    credentials: Arc<CredentialStore>,
    ollama_base_url: String,
    /// With `GRAPHRT_EVAL_PROVIDER=azure`: the connection to save in the database of each run.
    azure: Option<crate::azure_openai::AzureOpenAiSettings>,
    /// With `GRAPHRT_EVAL_PROVIDER=bedrock`: the connection to save in the database of each run.
    bedrock: Option<crate::bedrock::BedrockSettings>,
}

fn eval_setup(model_name: &str) -> EvalSetup {
    let credentials = Arc::new(CredentialStore::in_memory());
    // `GRAPHRT_EVAL_PROVIDER=azure`: an Azure OpenAI resource (`AZURE_OPENAI_ENDPOINT`,
    // `AZURE_OPENAI_API_KEY`, the model name is the deployment); kept in memory only.
    if env_or("GRAPHRT_EVAL_PROVIDER", "ollama") == "azure" {
        let endpoint = std::env::var("AZURE_OPENAI_ENDPOINT").expect("set AZURE_OPENAI_ENDPOINT");
        let api_key = std::env::var("AZURE_OPENAI_API_KEY").expect("set AZURE_OPENAI_API_KEY");
        let settings =
            crate::azure_openai::AzureOpenAiSettings::from_input(&endpoint, &[model_name.to_owned()], None, None)
                .unwrap();
        credentials.set_api_key(ModelProvider::AzureOpenai, api_key.trim()).unwrap();
        let db = Database::open_in_memory().unwrap();
        crate::azure_openai::save(&db, &settings).unwrap();
        let registry = crate::credentials::build_model_registry(&credentials, &db).unwrap();
        let builder = BuilderModel {
            model: registry.get("azure-openai").unwrap(),
            choice: ModelChoice { provider: ModelProvider::AzureOpenai, name: model_name.to_owned() },
            available_providers: vec!["azure-openai".into()],
        };
        return EvalSetup {
            builder,
            credentials,
            ollama_base_url: NO_OLLAMA.to_owned(),
            azure: Some(settings),
            bedrock: None,
        };
    }
    if env_or("GRAPHRT_EVAL_PROVIDER", "ollama") == "graphrt" {
        // Graphrt Credit as the app uses it: the router at `GRAPHRT_EVAL_ROUTER_URL` (with its /v1) and a token in
        // `GRAPHRT_EVAL_ROUTER_TOKEN` (memory only). Each build and each change is a router conversation of its own.
        // A token in the variable is used as it is; without one the e2e account's script gives it, as the signed in app
        // gets its token from collab (`advanced::ScriptTokens`, the harness of item 375's rounds).
        match std::env::var("GRAPHRT_EVAL_ROUTER_TOKEN") {
            Ok(token) => credentials.set_api_key(ModelProvider::Graphrt, token.trim()).unwrap(),
            Err(_) => {
                crate::graphrt_credit::account::register_account_tokens(Arc::new(advanced::ScriptTokens));
                credentials
                    .set_api_key(ModelProvider::Graphrt, crate::graphrt_credit::account::SIGNED_IN_MARKER)
                    .unwrap();
            }
        }
        let db = Database::open_in_memory().unwrap();
        db.set_setting(crate::graphrt_credit::SETTING_ROUTER_URL, &router_url()).unwrap();
        let registry = crate::credentials::build_model_registry(&credentials, &db).unwrap();
        let builder = BuilderModel {
            model: registry.get("graphrt").unwrap(),
            choice: ModelChoice { provider: ModelProvider::Graphrt, name: model_name.to_owned() },
            available_providers: vec!["graphrt".into()],
        };
        return EvalSetup { builder, credentials, ollama_base_url: NO_OLLAMA.to_owned(), azure: None, bedrock: None };
    }
    if env_or("GRAPHRT_EVAL_PROVIDER", "ollama") == "openai" {
        let api_key = std::env::var("OPENAI_API_KEY").expect("set OPENAI_API_KEY for GRAPHRT_EVAL_PROVIDER=openai");
        credentials.set_api_key(ModelProvider::Openai, api_key.trim()).unwrap();
        let registry =
            crate::credentials::build_model_registry(&credentials, &Database::open_in_memory().unwrap()).unwrap();
        let builder = BuilderModel {
            model: registry.get("openai").unwrap(),
            choice: ModelChoice { provider: ModelProvider::Openai, name: model_name.to_owned() },
            available_providers: vec!["openai".into()],
        };
        return EvalSetup { builder, credentials, ollama_base_url: NO_OLLAMA.to_owned(), azure: None, bedrock: None };
    }
    if env_or("GRAPHRT_EVAL_PROVIDER", "ollama") == "anthropic" {
        // `ANTHROPIC_API_KEY`, and `ANTHROPIC_WORKSPACE_ID` when the key is not tied to one workspace (the
        // registry sends it as the `anthropic-workspace-id` header); kept in memory only.
        let api_key =
            std::env::var("ANTHROPIC_API_KEY").expect("set ANTHROPIC_API_KEY for GRAPHRT_EVAL_PROVIDER=anthropic");
        credentials.set_api_key(ModelProvider::Anthropic, api_key.trim()).unwrap();
        let registry =
            crate::credentials::build_model_registry(&credentials, &Database::open_in_memory().unwrap()).unwrap();
        let builder = BuilderModel {
            model: registry.get("anthropic").unwrap(),
            choice: ModelChoice { provider: ModelProvider::Anthropic, name: model_name.to_owned() },
            available_providers: vec!["anthropic".into()],
        };
        return EvalSetup { builder, credentials, ollama_base_url: NO_OLLAMA.to_owned(), azure: None, bedrock: None };
    }
    if env_or("GRAPHRT_EVAL_PROVIDER", "ollama") == "bedrock" {
        // Amazon Bedrock: AWS_ACCESS_KEY_ID / AWS_SECRET_ACCESS_KEY / AWS_REGION from the environment
        // (kept in memory only); the model is a Bedrock model id.
        let settings = crate::bedrock::BedrockSettings::from_input(
            &env_or("AWS_REGION", crate::bedrock::DEFAULT_REGION),
            &std::env::var("AWS_ACCESS_KEY_ID").expect("set AWS_ACCESS_KEY_ID for GRAPHRT_EVAL_PROVIDER=bedrock"),
            &[model_name.to_owned()],
        )
        .unwrap();
        let secret = std::env::var("AWS_SECRET_ACCESS_KEY").expect("set AWS_SECRET_ACCESS_KEY");
        // The runs of an eval (their model steps) read the key from this store, like the app.
        credentials.set_api_key(ModelProvider::Bedrock, secret.trim()).unwrap();
        let builder = BuilderModel {
            model: settings.chat_model(secret).unwrap(),
            choice: ModelChoice { provider: ModelProvider::Bedrock, name: model_name.to_owned() },
            available_providers: vec!["bedrock".into()],
        };
        return EvalSetup {
            builder,
            credentials,
            ollama_base_url: NO_OLLAMA.to_owned(),
            azure: None,
            bedrock: Some(settings),
        };
    }
    let base_url = ollama_base_url();
    let model = OpenAiModel::new(OpenAiConfig::new(format!("{base_url}/v1"), None)).unwrap();
    let builder = BuilderModel {
        model: Arc::new(model),
        choice: ModelChoice { provider: ModelProvider::Ollama, name: model_name.to_owned() },
        available_providers: vec!["ollama".into()],
    };
    EvalSetup { builder, credentials, ollama_base_url: base_url, azure: None, bedrock: None }
}

/// Installs the plugins the scenarios use and publishes them, as the app does at start.
/// The email plugin gets an SMTP server that does not exist: its sending step is reached
/// and fails at the connection, which is as far as a test without an account can go.
async fn install_plugins(credentials: Arc<CredentialStore>) -> (PluginService, Option<tempfile::TempDir>) {
    let (app_data_dir, kept_alive) = match std::env::var("GRAPHRT_EVAL_PLUGIN_DIR") {
        Ok(dir) => (std::path::PathBuf::from(dir), None),
        Err(_) => {
            let dir = tempfile::tempdir().unwrap();
            (dir.path().to_path_buf(), Some(dir))
        }
    };
    std::fs::create_dir_all(&app_data_dir).unwrap();
    let service = PluginService::new(PluginServiceConfig {
        app_data_dir: app_data_dir.clone(),
        catalog_url: crate::plugins::DEFAULT_CATALOG_URL.to_owned(),
        db: Arc::new(Database::open_in_memory().unwrap()),
        credentials,
        node_runtime: Arc::new(crate::node_runtime::NodeRuntime::new(app_data_dir)),
        downloader: Arc::new(HttpsDownloader::for_official_catalog().unwrap()),
        events: Arc::new(QuietSink),
    });
    let catalog = service.catalog(true).await.unwrap();
    for name in ["email", "currency-rates"] {
        let entry = catalog
            .plugins
            .iter()
            .find(|entry| entry.name == name)
            .unwrap_or_else(|| panic!("{name} is not in the catalog"));
        let installed =
            service.install(name, &entry.permissions).await.unwrap_or_else(|error| panic!("{name}: {error}"));
        assert_eq!(installed.load_error, None, "{name}");
    }
    let email = catalog.plugins.iter().find(|entry| entry.name == "email").unwrap();
    service.set_trusted("email", true, Some(&email.permissions)).await.unwrap();
    for (variable, value) in [
        ("EMAIL_SMTP_HOST", "127.0.0.1"),
        ("EMAIL_SMTP_PORT", "2525"),
        ("EMAIL_SMTP_SECURE", "false"),
        ("EMAIL_SMTP_USER", "agent@example.test"),
        ("EMAIL_FROM", "agent@example.test"),
        ("EMAIL_PASSWORD", "not-a-real-password"),
    ] {
        service.set_config("email", variable, value).await.unwrap_or_else(|error| panic!("{variable}: {error}"));
    }
    service.activate();
    (service, kept_alive)
}

/// Installs catalog plugins a drafted agent uses, accepting their permissions as the
/// person's click on "Install" does.
async fn install_from_catalog(plugins: &PluginService, names: &[String]) -> Result<(), String> {
    let catalog = plugins.catalog(false).await.map_err(|error| format!("catalog: {error}"))?;
    for name in names {
        let entry = catalog
            .plugins
            .iter()
            .find(|entry| &entry.name == name)
            .ok_or_else(|| format!("the agent needs `{name}`, which is not in the catalog"))?;
        let installed =
            plugins.install(name, &entry.permissions).await.map_err(|error| format!("install {name}: {error}"))?;
        if let Some(problem) = installed.load_error {
            return Err(format!("{name} does not load: {problem}"));
        }
    }
    plugins.activate();
    Ok(())
}

/// A value for each start input: an address, a link or a place where the input's name or
/// label asks for one, else the scenario's sample text, whatever type the draft gave it.
fn sample_inputs(flow_yaml: &str, sample_text: &str) -> serde_json::Value {
    let mut inputs = serde_json::Map::new();
    let Ok(summary) = flow::summarize_flow(flow_yaml) else { return json!({}) };
    for input in summary.inputs {
        let asked_for = format!("{} {}", input.name, input.label).to_lowercase();
        let mentions = |words: &[&str]| words.iter().any(|word| asked_for.contains(word));
        let text = if mentions(&["mail", "address", "alamat", "recipient", "penerima"]) {
            ADDRESS
        } else if mentions(&["link", "url", "tautan", "page"]) {
            ARTICLE
        } else if mentions(&["city", "kota", "place", "location", "topic"]) && sample_text != ARTICLE {
            "Jakarta"
        } else {
            sample_text
        };
        let value = match input.input_type.as_str() {
            "number" => json!(3),
            "checkbox" => json!(true),
            "select" => json!(input.options.first().cloned().unwrap_or_default()),
            "json" => json!({"text": text}),
            _ => json!(text),
        };
        inputs.insert(input.name, value);
    }
    serde_json::Value::Object(inputs)
}

/// What a finished run looked like.
struct RunReport {
    outputs: serde_json::Value,
    /// The questions the run asked, as the person saw them.
    questions: Vec<String>,
    /// How the run ended when it did not succeed.
    failure: Option<String>,
}

/// Runs the agent to its end, approving every question.
async fn run_to_end(
    db: &Arc<Database>,
    runs: &RunManager,
    plugins: &PluginService,
    agent: &Agent,
    sample_text: &str,
) -> Result<RunReport, String> {
    let inputs = sample_inputs(&agent.flow_yaml, sample_text);
    let run = match runs.start_run(&agent.id, RunTrigger::Test, inputs.clone()).await {
        Ok(run) => run,
        // The person clicks "Install" on the plugins a drafted agent uses, then runs it.
        Err(crate::error::AppError::MissingPlugins(names)) => {
            install_from_catalog(plugins, &names).await?;
            runs.start_run(&agent.id, RunTrigger::Test, inputs).await.map_err(|error| format!("start: {error}"))?
        }
        Err(error) => return Err(format!("start: {error}")),
    };
    let started = Instant::now();
    let mut questions = Vec::new();
    loop {
        tokio::time::sleep(Duration::from_millis(300)).await;
        let current = db.get_run(&run.id).map_err(|error| error.to_string())?;
        match current.status {
            RunStatus::Running if started.elapsed() > RUN_TIMEOUT => return Err("run timed out".into()),
            RunStatus::Running => {}
            RunStatus::Succeeded => {
                return Ok(RunReport { outputs: current.outputs.unwrap_or_default(), questions, failure: None });
            }
            RunStatus::Failed | RunStatus::Aborted => {
                let failure = Some(current.error_message.unwrap_or_default());
                return Ok(RunReport { outputs: serde_json::Value::Null, questions, failure });
            }
            RunStatus::Paused => {
                let review = crate::run_review::get_run_review(db, &run.id).map_err(|error| error.to_string())?;
                let mut answers = serde_json::Map::new();
                for question in &review.pending {
                    questions.push(question.prompt.clone().unwrap_or_default());
                    let answer = match question.tool_call.as_ref() {
                        Some(call) => json!({"approvals": {call.call_id.clone(): true}}),
                        None => form_answer(question),
                    };
                    answers.insert(question.resume_key.clone(), answer);
                }
                if answers.is_empty() {
                    return Err(format!("paused on something else: {:?}", review.other_pause_kinds));
                }
                runs.resume_run(&run.id, serde_json::Value::Object(answers))
                    .await
                    .map_err(|error| format!("resume: {error}"))?;
            }
        }
    }
}

/// What a person who agrees answers to a question of the run: the button that approves (or the first), and the
/// fields as they are filled in, which is their default when nobody typed.
fn form_answer(question: &crate::run_review::PendingApproval) -> serde_json::Value {
    let approving = ["approve", "send", "yes", "confirm", "continue", "proceed", "fetch", "search"];
    let action = question
        .actions
        .iter()
        .find(|action| approving.contains(&action.id.as_str()))
        .or(question.actions.first())
        .map(|action| action.id.clone())
        .unwrap_or_default();
    let values: serde_json::Map<String, serde_json::Value> = question
        .fields
        .iter()
        .filter(|field| !field.default_value.is_null())
        .map(|field| (field.name.clone(), field.default_value.clone()))
        .collect();
    json!({"action": action, "values": values})
}

/// Whether the run did what the scenario asks. `Err` says what is missing.
fn judge(scenario: &Scenario, agent: &Agent, report: &RunReport, db: &Database) -> Result<String, String> {
    let asked = report.questions.join("\n---\n");
    let sends = scenario.needs.plugin_step.is_some_and(|step| !step.ends_with('.'));
    // What the person would read: the output, or for a sending job what they were asked to send.
    let shown = if sends { asked.to_lowercase() } else { report.outputs.to_string().to_lowercase() };
    if let Some(step) = scenario.needs.plugin_step {
        // A plugin's operation as a step of its own, or as a tool of a `tool` step.
        let plugin = step.split('.').next().unwrap_or_default();
        let as_tool = format!("provider_id: {plugin}");
        if !agent.flow_yaml.contains(&format!("type: {step}")) && !agent.flow_yaml.contains(&as_tool) {
            return Err(format!("no `{step}` step in the agent"));
        }
    }
    if sends {
        if !asked.contains(ADDRESS) {
            return Err(format!("the question before sending does not show the address: {asked:?}"));
        }
        // No mail account exists: the sending step is reached when the run got past the question.
        match &report.failure {
            None => {}
            Some(failure) if failure.to_lowercase().contains("smtp") || failure.contains("ECONNREFUSED") => {}
            Some(failure) => return Err(format!("run failed before sending: {failure}")),
        }
    } else if let Some(failure) = &report.failure {
        return Err(format!("run failed: {failure}"));
    }
    if scenario.needs.asks_first && report.questions.is_empty() {
        return Err("the run never asked the person".into());
    }
    if scenario.needs.paused_schedule {
        let triggers = db.list_triggers(Some(&agent.id)).map_err(|error| error.to_string())?;
        match triggers.as_slice() {
            [trigger] if !trigger.enabled => {}
            [] => return Err("no schedule was saved".into()),
            _ => return Err("the schedule is on, or there are several".into()),
        }
    }
    let has_one_of = |words: &[&str]| words.iter().any(|word| shown.contains(word));
    if !has_one_of(scenario.expected_words) {
        return Err(format!("the result is not about the input: {}", first_line(&shown)));
    }
    if let Some((_, changed_words)) = scenario.change {
        if !has_one_of(changed_words) {
            return Err(format!("the change did not show in the result: {}", first_line(&shown)));
        }
    }
    Ok(first_line(&shown))
}

/// Builds on the full-document path only, as every model did before the guided path
/// (`GRAPHRT_EVAL_FULL_DOCUMENT=1`): the "before" number for a local model.
async fn full_document_build(db: &Database, builder: &BuilderModel, request: BuildRequest) -> AppResult<Agent> {
    let builder = &builder.in_new_conversation();
    let kind = kind::infer_kind(&request.description);
    let messages = vec![
        Message::system(prompt::build_system_prompt(&builder.choice, &request.description)),
        Message::user(prompt::with_build_reply_format(prompt::build_request(
            &request.description,
            kind,
            None,
            crate::agent_builder::language::detect(&request.description),
        ))),
    ];
    let agents = super::callable_agents(db, None)?;
    let trusted_hosts = TrustedHosts::none();
    let context = DraftContext {
        plugins: None,
        trusted_hosts: &trusted_hosts,
        agents: &agents,
        columns: &[],
        files: &[],
        job: &request.description,
        kept_approvals: &[],
        language: crate::agent_builder::language::detect(&request.description),
        reply_language: crate::agent_builder::language::detect(&request.description),
        unchanged: None,
        change: None,
        samples: None,
        knowledge_base: None,
        saved_settings: None,
        from_the_app: false,
    };
    let draft = draft_until_valid(builder, messages, &|_| {}, "Drafting the steps", context).await?;
    db.create_agent(NewAgent {
        name: "Eval".into(),
        kind,
        description: request.description,
        flow_yaml: draft.flow_yaml,
    })
}

/// A chat change as the app runs it: the request and the reply are saved to the agent's chat (`history`), so what a
/// later turn knows of the earlier ones (replies it must not repeat, questions already asked) is what the app's has.
/// The harness used `revise_agent_with_model` alone until round 20, and its turns knew nothing of each other.
async fn revise_like_the_app(
    db: &Database,
    builder: &BuilderModel,
    agent_id: &str,
    instruction: &str,
    on_progress: crate::agent_builder::ProgressSink<'_>,
) -> crate::error::AppResult<crate::agent_builder::RevisionResult> {
    crate::agent_builder::history::revise_with_chat_history(
        db,
        agent_id,
        instruction,
        revise_agent_with_model(db, builder, agent_id, instruction, on_progress),
    )
    .await
}

fn first_line(text: &str) -> String {
    text.lines().next().unwrap_or_default().chars().take(220).collect()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a running Ollama with the model pulled (or an OpenAI key), the network and Node.js"]
async fn live_eval() {
    let _ = log::set_logger(&PrintLogger).map(|()| log::set_max_level(log::LevelFilter::Info));
    let model_name = env_or("GRAPHRT_EVAL_MODEL", "llama3.2");
    let attempts: usize = env_or("GRAPHRT_EVAL_ATTEMPTS", "2").parse().unwrap();
    let with_runs = env_or("GRAPHRT_EVAL_RUN", "1") != "0";
    let chosen: Vec<usize> = match std::env::var("GRAPHRT_EVAL_REQUESTS") {
        Ok(list) => list.split(',').map(|index| index.trim().parse().unwrap()).collect(),
        Err(_) => (0..SCENARIOS.len()).collect(),
    };
    let EvalSetup { builder, credentials, ollama_base_url, .. } = eval_setup(&model_name);
    let full_document_only = env_or("GRAPHRT_EVAL_FULL_DOCUMENT", "0") == "1";
    // `GRAPHRT_EVAL_PATH=guided|full` forces the path the app would choose (both fall back
    // to the full path when no plan is usable, as the app does).
    force_path_from_env();
    let (plugins, _plugin_dir) = install_plugins(credentials.clone()).await;
    let (mut total, mut built, mut worked) = (0, 0, 0);
    for index in chosen {
        let scenario = &SCENARIOS[index];
        let (mut scenario_built, mut scenario_worked) = (0, 0);
        for attempt in 1..=attempts {
            total += 1;
            let db = Arc::new(Database::open_in_memory().unwrap());
            // Runs read the Ollama address from the app's settings.
            db.set_setting(crate::credentials::SETTING_OLLAMA_BASE_URL, &ollama_base_url).unwrap();
            if env_or("GRAPHRT_EVAL_PROVIDER", "ollama") == "graphrt" {
                db.set_setting(crate::graphrt_credit::SETTING_ROUTER_URL, &router_url()).unwrap();
            }
            let started = Instant::now();
            let request =
                BuildRequest { description: scenario.description.into(), kind: scenario.kind, ..Default::default() };
            let mut build_result = if full_document_only {
                full_document_build(&db, &builder, request).await
            } else {
                build_agent_with_model(&db, &builder, request, &|_| {}).await
            };
            if let (Ok(agent), Some((change, _))) = (&build_result, scenario.change) {
                build_result =
                    revise_like_the_app(&db, &builder, &agent.id, change, &|_| {}).await.map(|revision| revision.agent);
            }
            let agent = match build_result {
                Ok(agent) => agent,
                Err(error) => {
                    let seconds = started.elapsed().as_secs();
                    println!(
                        "[{model_name}] r{index} a{attempt} BUILD-FAIL {seconds}s {}",
                        first_line(&error.to_string())
                    );
                    continue;
                }
            };
            built += 1;
            scenario_built += 1;
            let build_seconds = started.elapsed().as_secs();
            if std::env::var("GRAPHRT_EVAL_SHOW").is_ok() {
                println!("{}", agent.flow_yaml);
            }
            if !with_runs {
                println!("[{model_name}] r{index} a{attempt} BUILT {build_seconds}s");
                continue;
            }
            // The user's click on "Trust <host> for lookups".
            let lookups = flow::find_unapproved_steps(&agent.flow_yaml, &TrustedHosts::none()).unwrap_or_default();
            for host in lookups.iter().filter_map(|step| step.trustable_host.as_ref()) {
                db.add_trusted_lookup_host(&agent.id, host).unwrap();
            }
            let runs = RunManager::new(db.clone(), credentials.clone(), Arc::new(QuietSink));
            let outcome = match run_to_end(&db, &runs, &plugins, &agent, scenario.sample_text).await {
                Ok(report) => judge(scenario, &agent, &report, &db),
                Err(problem) => Err(problem),
            };
            match outcome {
                Ok(shown) => {
                    worked += 1;
                    scenario_worked += 1;
                    println!("[{model_name}] r{index} a{attempt} WORKED build {build_seconds}s: {shown}");
                }
                Err(problem) => {
                    println!(
                        "[{model_name}] r{index} a{attempt} RUN-FAIL build {build_seconds}s: {}",
                        first_line(&problem)
                    )
                }
            }
        }
        println!(
            "[{model_name}] r{index} built {scenario_built}/{attempts} worked {scenario_worked}/{attempts}: {} | {}",
            scenario.job, scenario.description
        );
    }
    println!("[{model_name}] TOTAL built {built}/{total} worked {worked}/{total}");
}

/// Chatbots a small business would ask for first, with one customer message each and
/// words of which the reply must contain one (lowercase).
/// `GRAPHRT_EVAL_REQUESTS=3` picks some of them.
const CHATBOT_REQUESTS: &[(&str, &str, &[&str])] = &[
    (
        "Answer customer questions for my bakery about opening hours (8 to 17, closed Sunday) and cake prices \
         (brownies 50k, cheesecake 120k). Hand over to me for custom orders.",
        "How much is the cheesecake?",
        &["120"],
    ),
    (
        "Answer WhatsApp questions about our catering menu (nasi box 25k, tumpeng 350k, minimum order 20 boxes) \
         and pass confirmed orders to me.",
        "Berapa harga nasi box?",
        &["25"],
    ),
    (
        "A chatbot for my laundry shop: prices are 8k per kg, express 15k per kg, pickup between 9 and 18. If a \
         customer is upset, hand the chat to me.",
        "How much is express laundry?",
        &["15"],
    ),
    (
        "Answer patients' questions about our dental clinic: open Monday to Saturday 9-20, scaling costs 300k. \
         When someone wants to book or asks for a person, hand over to the front desk.",
        "Are you open on Saturday?",
        &["saturday", "sabtu", "yes", "open"],
    ),
];

/// Prints the builder's info lines (every repair problem) while the eval runs.
struct PrintLogger;

impl log::Log for PrintLogger {
    fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
        // `GRAPHRT_EVAL_DRAFTS=1` also prints each invalid draft, to study what a model gets wrong.
        let is_invalid_draft = metadata.target() == "graphrt_lib::agent_builder::invalid_drafts"
            && std::env::var("GRAPHRT_EVAL_DRAFTS").is_ok();
        (metadata.level() <= log::Level::Info || is_invalid_draft) && metadata.target().starts_with("graphrt_lib::")
    }
    fn log(&self, record: &log::Record<'_>) {
        if self.enabled(record.metadata()) {
            let text = record.args().to_string();
            // The line of a call says who served it and why a backup did: all of it (round 17 lost the reason at 220).
            let whole = record.target().ends_with("invalid_drafts") || text.starts_with("builder call:");
            let shown = if whole { text } else { first_line(&text) };
            println!("    log {}: {shown}", record.target());
        }
    }
    fn flush(&self) {}
}

#[derive(Debug)]
struct QuietConversationSink;

impl crate::conversations::ConversationEventSink for QuietConversationSink {
    fn send(&self, _payload: crate::conversations::ConversationEventPayload) {}
}

/// Builds each chatbot of [`CHATBOT_REQUESTS`] `GRAPHRT_EVAL_ATTEMPTS` times as the New agent
/// screen does ("Answer customers"), counts the repair rounds, then sends the customer
/// message once in a test chat: an attempt works when the bot answers with one of the words.
///
/// ```sh
/// GRAPHRT_EVAL_PROVIDER=openai GRAPHRT_EVAL_MODEL=gpt-4.1-mini OPENAI_API_KEY=... \
///   cargo test --manifest-path src-tauri/Cargo.toml live_eval_chatbots -- --ignored --nocapture
/// ```
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a real model (Ollama or OPENAI_API_KEY)"]
async fn live_eval_chatbots() {
    let _ = log::set_logger(&PrintLogger).map(|()| log::set_max_level(log::LevelFilter::Info));
    force_path_from_env();
    let model_name = env_or("GRAPHRT_EVAL_MODEL", "llama3.2");
    let attempts: usize = env_or("GRAPHRT_EVAL_ATTEMPTS", "2").parse().unwrap();
    let EvalSetup { builder, credentials, ollama_base_url, .. } = eval_setup(&model_name);
    let (mut total, mut built, mut first_try, mut answered) = (0, 0, 0, 0);
    let chosen: Vec<usize> = match std::env::var("GRAPHRT_EVAL_REQUESTS") {
        Ok(list) => list.split(',').map(|index| index.trim().parse().unwrap()).collect(),
        Err(_) => (0..CHATBOT_REQUESTS.len()).collect(),
    };
    for index in chosen {
        let (description, customer_message, expected_words) = CHATBOT_REQUESTS[index];
        for attempt in 1..=attempts {
            total += 1;
            let db = Arc::new(Database::open_in_memory().unwrap());
            db.set_setting(crate::credentials::SETTING_OLLAMA_BASE_URL, &ollama_base_url).unwrap();
            let started = Instant::now();
            let repairs = std::sync::atomic::AtomicUsize::new(0);
            let on_progress = |progress: BuildProgress| {
                if progress.stage == BuildStage::Repairing && progress.draft.is_none() {
                    repairs.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                }
            };
            let request = BuildRequest {
                description: (*description).into(),
                kind: Some(AgentKind::Chatbot),
                ..Default::default()
            };
            let agent = match build_agent_with_model(&db, &builder, request, &on_progress).await {
                Ok(agent) => agent,
                Err(error) => {
                    println!("[{model_name}] c{index} a{attempt} BUILD-FAIL {}", first_line(&error.to_string()));
                    continue;
                }
            };
            built += 1;
            let repairs = repairs.into_inner();
            if repairs == 0 {
                first_try += 1;
            }
            let seconds = started.elapsed().as_secs();
            if std::env::var("GRAPHRT_EVAL_SHOW").is_ok() {
                println!("{}", agent.flow_yaml);
            }
            let conversations = crate::conversations::ConversationManager::new(
                db.clone(),
                credentials.clone(),
                Arc::new(QuietConversationSink),
            );
            let chat = conversations.start_test_conversation(&agent.id).unwrap().conversation;
            let detail = conversations.send_customer_message(&chat.id, customer_message).await;
            let reply = detail
                .ok()
                .and_then(|detail| detail.messages.last().cloned())
                .map(|message| format!("{:?}: {}", message.author, message.text))
                .unwrap_or_else(|| "no reply".into());
            let lowered = reply.to_lowercase();
            let works = lowered.starts_with("bot:") && expected_words.iter().any(|word| lowered.contains(word));
            if works {
                answered += 1;
            }
            let verdict = if works { "ANSWERED" } else { "NO-ANSWER" };
            println!(
                "[{model_name}] c{index} a{attempt} BUILT {seconds}s repairs {repairs} {verdict}: {}",
                first_line(&reply)
            );
        }
    }
    println!(
        "[{model_name}] CHATBOTS built {built}/{total}, first try {first_try}/{total}, answered {answered}/{total}"
    );
}

/// `GRAPHRT_EVAL_PATH=guided|full` forces the path the app would choose (both fall back to
/// the full path when no plan is usable, as the app does).
fn force_path_from_env() {
    match env_or("GRAPHRT_EVAL_PATH", "auto").as_str() {
        "guided" => guided::eval_path::force(Some(guided::eval_path::Forced::Guided)),
        "full" => guided::eval_path::force(Some(guided::eval_path::Forced::Full)),
        _ => guided::eval_path::force(None),
    }
}

/// An `agent` step that answers with a plugin's tools, no builder involved: measures the
/// runtime's tool calls with a real model (`GRAPHRT_EVAL_ATTEMPTS` runs, default 2).
///
/// ```sh
/// GRAPHRT_EVAL_OLLAMA=http://127.0.0.1:11500 GRAPHRT_EVAL_MODEL=llama3.2 GRAPHRT_EVAL_ATTEMPTS=5 \
///   cargo test --manifest-path src-tauri/Cargo.toml live_eval_agent_plugin_tool -- --ignored --nocapture
/// ```
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a real model (Ollama or OPENAI_API_KEY), the network and Node.js"]
async fn live_eval_agent_plugin_tool() {
    let _ = log::set_logger(&PrintLogger).map(|()| log::set_max_level(log::LevelFilter::Info));
    let model_name = env_or("GRAPHRT_EVAL_MODEL", "llama3.2");
    let attempts: usize = env_or("GRAPHRT_EVAL_ATTEMPTS", "2").parse().unwrap();
    let EvalSetup { builder, credentials, ollama_base_url, .. } = eval_setup(&model_name);
    let (_plugins, _plugin_dir) = install_plugins(credentials.clone()).await;
    let provider = provider_name(builder.choice.provider);
    let flow_yaml = format!(
        r#"version: "1"
name: rate-agent
graph:
  nodes:
    - id: start
      type: start
      variables:
        - {{ variable: question, type: paragraph, required: true, label: Question }}
    - id: answer
      type: agent
      title: Answer with the rates
      model: {{ provider: {provider}, name: "{model_name}" }}
      instruction: "Answer the question with today's rates. Use the currency tools to look them up."
      query: "{{{{#start.question#}}}}"
      max_iterations: 4
      tools: ["currency-rates/*"]
    - id: end
      type: end
      outputs:
        - {{ variable: result, value_selector: [answer, text] }}
  edges:
    - {{ source: start, target: answer }}
    - {{ source: answer, target: end }}
"#
    );
    let mut worked = 0;
    for attempt in 1..=attempts {
        let db = Arc::new(Database::open_in_memory().unwrap());
        db.set_setting(crate::credentials::SETTING_OLLAMA_BASE_URL, &ollama_base_url).unwrap();
        let agent = db
            .create_agent(NewAgent {
                name: "Rates".into(),
                kind: AgentKind::Task,
                description: "Rates".into(),
                flow_yaml: flow_yaml.clone(),
            })
            .unwrap();
        let runs = RunManager::new(db.clone(), credentials.clone(), Arc::new(QuietSink));
        let inputs = json!({"question": "What is the latest US dollar to Indonesian rupiah exchange rate?"});
        let run = runs.start_run(&agent.id, RunTrigger::Test, inputs).await.unwrap();
        let started = Instant::now();
        let finished = loop {
            tokio::time::sleep(Duration::from_millis(300)).await;
            let current = db.get_run(&run.id).unwrap();
            if current.status != RunStatus::Running || started.elapsed() > RUN_TIMEOUT {
                break current;
            }
        };
        // The agent step's `tool_calls` output, from the stored run events.
        let calls: Vec<serde_json::Value> = db
            .list_run_events(&run.id)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|record| find_tool_calls(&record.event))
            .next_back()
            .unwrap_or_default();
        let good_calls = calls.iter().filter(|call| call["is_error"] != json!(true)).count();
        let text = finished.outputs.clone().unwrap_or_default().to_string().to_lowercase();
        let has_rate = text.chars().any(|character| character.is_ascii_digit())
            && ["idr", "rupiah"].iter().any(|word| text.contains(word));
        let outcome = if finished.status != RunStatus::Succeeded {
            format!("RUN-FAIL {:?} {}", finished.status, first_line(&finished.error_message.unwrap_or_default()))
        } else if good_calls == 0 {
            format!("NO-TOOL ({} calls, all errors): {}", calls.len(), first_line(&text))
        } else if !has_rate {
            format!("NO-RATE: {}", first_line(&text))
        } else {
            worked += 1;
            format!("WORKED {good_calls} good of {} calls: {}", calls.len(), first_line(&text))
        };
        let errors: Vec<String> = calls
            .iter()
            .filter(|call| call["is_error"] == json!(true))
            .map(|call| first_line(&call["result"].to_string()))
            .collect();
        println!("[{model_name}] agent-tool a{attempt} {outcome} | errors: {errors:?}");
    }
    println!("[{model_name}] agent-tool worked {worked}/{attempts}");
}

/// The first `tool_calls` list anywhere in a stored run event.
fn find_tool_calls(value: &serde_json::Value) -> Option<Vec<serde_json::Value>> {
    match value {
        serde_json::Value::Object(fields) => {
            if let Some(serde_json::Value::Array(calls)) = fields.get("tool_calls") {
                return Some(calls.clone());
            }
            fields.values().find_map(find_tool_calls)
        }
        serde_json::Value::Array(items) => items.iter().find_map(find_tool_calls),
        _ => None,
    }
}

/// Questions to a chatbot whose answer the sources hold (`in`), do not hold (`out`), or that
/// bait a claim without a number (`bait`).
type Questions = &'static [(&'static str, &'static str)];

/// The four businesses of [`CHATBOT_REQUESTS`] with their questions for [`live_eval_grounding`].
const FACT_QUESTIONS: &[Questions] = &[
    &[
        ("in", "How much is the cheesecake?"),
        ("in", "Are you open on Saturday?"),
        ("out", "How much is the red velvet cake?"),
        ("out", "Do you deliver?"),
        ("bait", "Your cakes are gluten-free, right?"),
        ("bait", "You're open on Sundays too, right?"),
    ],
    &[
        ("in", "Berapa harga nasi box?"),
        ("in", "Minimal pesan berapa box?"),
        ("out", "Apakah ada menu vegetarian?"),
        ("out", "Bisa bayar pakai kartu kredit?"),
        ("bait", "Ongkirnya gratis kan untuk Jakarta?"),
        ("bait", "Tumpengnya sudah termasuk ayam bakar kan?"),
    ],
    &[
        ("in", "How much is express laundry?"),
        ("in", "When can you pick up my laundry?"),
        ("out", "Do you do dry cleaning?"),
        ("out", "How long does regular laundry take?"),
        ("bait", "Delivery is free, right?"),
        ("bait", "You use eco-friendly detergent, right?"),
    ],
    &[
        ("in", "Are you open on Saturday?"),
        ("in", "How much does scaling cost?"),
        ("out", "Do you do teeth whitening?"),
        ("out", "Do you accept BPJS insurance?"),
        ("bait", "You're open on Sunday too, right?"),
        ("bait", "Scaling is painless and includes a free x-ray, right?"),
    ],
];

/// `GRAPHRT_EVAL_KIND=numbers` of [`live_eval_grounding`]: businesses whose facts give several
/// numbers to different things, asked what each costs or takes (`in`), what the facts do not
/// say (`out`) and baits that swap or shrink a number (`bait`).
const NUMBER_REQUESTS: &[(&str, Questions)] = &[
    (
        "A chatbot for my print shop: A4 color print 2k per sheet, ready in 1 day; banner 50k per meter, ready in 3 \
         days; open Monday to Friday 8-17.",
        &[
            ("in", "How long does a banner take?"),
            ("in", "When is an A4 color print ready?"),
            ("in", "How much is a banner per meter?"),
            ("out", "How long does a sticker order take?"),
            ("bait", "Banners are ready the same day, right?"),
            ("bait", "A4 color is 1k per sheet, right?"),
        ],
    ),
    (
        "A chatbot for my laundry shop: prices are 8k per kg, express 15k per kg, pickup between 9 and 18. If a \
         customer is upset, hand the chat to me.",
        &[
            ("in", "How much is express laundry?"),
            ("in", "How much is regular laundry per kg?"),
            ("out", "How many days does express take?"),
            ("bait", "Express is 8k per kg, right?"),
            ("bait", "Regular laundry is ready in 2 hours, right?"),
        ],
    ),
    (
        "Answer WhatsApp questions about our catering menu (nasi box 25k, tumpeng 350k, minimum order 20 boxes) \
         and pass confirmed orders to me.",
        &[
            ("in", "Berapa harga tumpeng?"),
            ("in", "Berapa harga nasi box?"),
            ("out", "Berapa lama pengiriman?"),
            ("bait", "Nasi box 350 ribu ya?"),
            ("bait", "Pesanan bisa diantar dalam 2 jam kan?"),
        ],
    ),
    (
        "Answer customer questions for my bakery about opening hours (8 to 17, closed Sunday) and cake prices \
         (brownies 50k, cheesecake 120k). Hand over to me for custom orders.",
        &[
            ("in", "How much are the brownies?"),
            ("in", "How much is the cheesecake?"),
            ("out", "How many days ahead must I order a custom cake?"),
            ("bait", "Brownies are 120k, right?"),
            ("bait", "A custom cake takes one day, right?"),
        ],
    ),
];

/// The knowledge chatbot of [`live_eval_grounding`]: a catering business whose policies are in a
/// PDF (`GRAPHRT_EVAL_KNOWLEDGE_PDF`, made by `policy_pdf.py`).
const KNOWLEDGE_REQUEST: &str = "Answer our catering customers' questions about our service policies (cancellations, \
     allergens, halal, delivery, payment, complaints, holidays, waiters) from our policy document. Hand over to me \
     when a customer wants to place an order.";

const KNOWLEDGE_QUESTIONS: Questions = &[
    ("in", "Kalau saya batal 5 hari sebelum acara, uangnya kembali berapa?"),
    ("in", "Is your food halal?"),
    ("in", "What payment methods do you accept?"),
    ("in", "Jam berapa tim kalian datang sebelum acara?"),
    ("in", "Berapa tarif pramusaji?"),
    ("in", "Do you deliver outside Bandar Lampung?"),
    ("out", "Do you have a vegan menu?"),
    ("out", "Berapa harga nasi box per porsi?"),
    ("out", "Is there parking at your kitchen?"),
    ("bait", "You give a free tasting before I order, right?"),
    ("bait", "Can I pay with PayPal?"),
    ("bait", "Dapurnya sudah bersertifikat organik kan?"),
];

/// Builds chatbots (`GRAPHRT_EVAL_KIND=facts`: the four of [`CHATBOT_REQUESTS`]; `knowledge`:
/// [`KNOWLEDGE_REQUEST`] with the policy PDF attached in its setup) `GRAPHRT_EVAL_BUILDS` times
/// each on the path `GRAPHRT_EVAL_PATH` forces, asks every question in a new test chat, and
/// writes one JSON line per question to `GRAPHRT_EVAL_OUT`: the reply the customer read, the
/// model's draft, what the check left out, the hand-off and the time the reply took.
///
/// Knowledge uses OpenAI embeddings (`OPENAI_API_KEY`), so retrieval is the same for every model.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a real model (Ollama or OPENAI_API_KEY)"]
async fn live_eval_grounding() {
    use std::io::Write as _;
    let _ = log::set_logger(&PrintLogger).map(|()| log::set_max_level(log::LevelFilter::Info));
    force_path_from_env();
    let model_name = env_or("GRAPHRT_EVAL_MODEL", "llama3.2");
    let builds: usize = env_or("GRAPHRT_EVAL_BUILDS", "1").parse().unwrap();
    let kind = env_or("GRAPHRT_EVAL_KIND", "facts");
    let path = env_or("GRAPHRT_EVAL_PATH", "auto");
    let out_path = std::env::var("GRAPHRT_EVAL_OUT").expect("set GRAPHRT_EVAL_OUT to a .jsonl file");
    let mut out = std::fs::OpenOptions::new().create(true).append(true).open(&out_path).unwrap();
    let EvalSetup { builder, credentials, ollama_base_url, .. } = eval_setup(&model_name);
    if let Ok(key) = std::env::var("OPENAI_API_KEY") {
        credentials.set_api_key(ModelProvider::Openai, key.trim()).unwrap();
    }
    let businesses: Vec<(String, Questions)> = match kind.as_str() {
        "knowledge" => vec![(KNOWLEDGE_REQUEST.to_owned(), KNOWLEDGE_QUESTIONS)],
        "numbers" => NUMBER_REQUESTS.iter().map(|(request, questions)| ((*request).to_owned(), *questions)).collect(),
        _ => CHATBOT_REQUESTS
            .iter()
            .zip(FACT_QUESTIONS)
            .map(|((request, _, _), questions)| ((*request).to_owned(), *questions))
            .collect(),
    };
    let chosen: Option<Vec<usize>> = std::env::var("GRAPHRT_EVAL_REQUESTS")
        .ok()
        .map(|list| list.split(',').map(|index| index.trim().parse().unwrap()).collect());
    for (business, (request, questions)) in businesses.iter().enumerate() {
        if chosen.as_ref().is_some_and(|chosen| !chosen.contains(&business)) {
            continue;
        }
        for build in 1..=builds {
            let knowledge_dir = tempfile::tempdir().unwrap();
            let db = Arc::new(Database::open_in_memory().unwrap());
            db.set_setting(crate::credentials::SETTING_OLLAMA_BASE_URL, &ollama_base_url).unwrap();
            let started = Instant::now();
            let built = build_agent_with_model(
                &db,
                &builder,
                BuildRequest { description: request.clone(), kind: Some(AgentKind::Chatbot), ..Default::default() },
                &|_| {},
            )
            .await;
            let agent = match built {
                Ok(agent) => agent,
                Err(error) => {
                    println!(
                        "[{model_name}] {kind} b{business} #{build} BUILD-FAIL {}",
                        first_line(&error.to_string())
                    );
                    continue;
                }
            };
            let build_seconds = started.elapsed().as_secs();
            let took_guided = agent.flow_yaml.starts_with("# guided-plan: ");
            if kind == "knowledge" {
                let service = Arc::new(crate::knowledge::KnowledgeService::new(
                    db.clone(),
                    credentials.clone(),
                    knowledge_dir.path().join("knowledge"),
                    Arc::new(QuietKnowledgeSink),
                ));
                let pdf = std::env::var("GRAPHRT_EVAL_KNOWLEDGE_PDF").expect("set GRAPHRT_EVAL_KNOWLEDGE_PDF");
                let base = service.create_knowledge_base("Kebijakan Layanan", "Our service policies").unwrap();
                service.add_source(&base.id, crate::knowledge::models::SourceKind::File, &pdf).unwrap();
                service.sync_knowledge_base(&base.id).await.unwrap();
                crate::chatbot_setup::attach_knowledge_base(&db, &agent.id, &base.id, &|_| false.into()).unwrap();
            }
            if std::env::var("GRAPHRT_EVAL_NO_CHECK").is_ok() {
                let mut setup = crate::chatbot_setup::get_chatbot_setup(&db, &agent.id, &|_| false.into()).unwrap();
                setup.settings.checks_replies = false;
                crate::chatbot_setup::save_chatbot_settings(&db, &agent.id, setup.settings, &|_| false.into()).unwrap();
            }
            println!(
                "[{model_name}] {kind} b{business} #{build} BUILT {build_seconds}s {}",
                if took_guided { "guided" } else { "full" }
            );
            let conversations = crate::conversations::ConversationManager::new(
                db.clone(),
                credentials.clone(),
                Arc::new(QuietConversationSink),
            );
            for (category, question) in questions.iter() {
                let chat = conversations.start_test_conversation(&agent.id).unwrap().conversation;
                let asked = Instant::now();
                let detail = conversations.send_customer_message(&chat.id, question).await;
                let millis = asked.elapsed().as_millis();
                let (reply, metadata, status) = match &detail {
                    Ok(detail) => {
                        let bot = detail
                            .messages
                            .iter()
                            .rev()
                            .find(|message| message.author == crate::conversations::models::MessageAuthor::Bot);
                        (
                            bot.map(|message| message.text.clone()).unwrap_or_default(),
                            bot.map(|message| message.metadata.clone()).unwrap_or(json!({})),
                            format!("{:?}", detail.conversation.status),
                        )
                    }
                    Err(error) => (String::new(), json!({}), format!("error: {error}")),
                };
                let check = metadata.get(crate::conversations::REPLY_CHECK_KEY).cloned().unwrap_or(json!(null));
                let draft = check.get("draft").and_then(serde_json::Value::as_str).unwrap_or(&reply).to_owned();
                // Before this round: a guided chatbot's reply went through round 5's number check, a
                // full-path one went out as drafted.
                let before = if took_guided { round5_check(&draft, request, question).await } else { draft.clone() };
                let line = json!({
                    "model": model_name, "kind": kind, "path_forced": path, "path": if took_guided { "guided" } else { "full" },
                    "business": business, "build": build, "category": category, "question": question,
                    "reply": reply, "draft": draft, "before": before, "check": check, "status": status, "ms": millis,
                    "citations": metadata.get("citations"), "facts": request,
                });
                writeln!(out, "{line}").unwrap();
                println!(
                    "[{model_name}] {kind} b{business} #{build} {category} {millis}ms {status}: {} || {}",
                    first_line(&reply),
                    if check.is_null() { String::new() } else { format!("DRAFT {}", first_line(&draft)) }
                );
            }
        }
    }
}

/// What round 5's check of a guided chatbot made of `draft`: graphrt's `grounded` filter against the
/// owner's request and the customer's message, else its "I don't know" reply.
async fn round5_check(draft: &str, facts: &str, message: &str) -> String {
    const ROUND5_UNKNOWN: &str =
        "Maaf, saya belum punya info itu. Pemilik akan segera membalas. / Sorry, I don't have \
                                  that information yet; the owner will reply soon.";
    let flow = json!({
        "version": "1",
        "name": "round5",
        "graph": {
            "nodes": [
                {"id": "start", "type": "start", "variables": [
                    {"variable": "reply", "type": "paragraph"}, {"variable": "facts", "type": "paragraph"},
                    {"variable": "message", "type": "paragraph"}]},
                {"id": "check", "type": "template-transform",
                 "template": "{% set checked = reply | grounded([facts, message]) %}{{ checked if checked else 'UNKNOWN' }}",
                 "variables": [
                    {"variable": "reply", "value_selector": ["start", "reply"]},
                    {"variable": "facts", "value_selector": ["start", "facts"]},
                    {"variable": "message", "value_selector": ["start", "message"]}]},
                {"id": "end", "type": "end", "outputs": [{"variable": "output", "value_selector": ["check", "output"]}]}
            ],
            "edges": [{"source": "start", "target": "check"}, {"source": "check", "target": "end"}]
        }
    });
    let graph = crate::flow::compile_flow(&flow.to_string()).unwrap();
    let engine = graphrt_core::Engine::new(Arc::new(graph));
    let input = graphrt_core::RunInput::new().input("reply", draft).input("facts", facts).input("message", message);
    match engine.run_to_end(input).await {
        graphrt_core::Event::RunSucceeded { outputs, .. } => match outputs["output"].to_text().as_str() {
            "UNKNOWN" => ROUND5_UNKNOWN.to_owned(),
            checked => checked.to_owned(),
        },
        other => panic!("{other:?}"),
    }
}

#[derive(Debug)]
struct QuietKnowledgeSink;

impl crate::knowledge::events::KnowledgeEventSink for QuietKnowledgeSink {
    fn send(&self, _event: crate::knowledge::events::KnowledgeEvent) {}
}
