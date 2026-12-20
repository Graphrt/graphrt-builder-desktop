//! Runs the document of a test run and gathers what each step gave.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt;
use graphrt_core::{Event, IndexMap, RunInput, Value};
use serde_json::Value as Json;

use super::fixture::FixtureModel;
use super::rewrite::{Mode, Plan, FIXTURE_PROVIDER};
use crate::agent_files::{AgentFiles, FileAccess, FileScope};
use crate::credentials::{CredentialStore, ModelProvider};
use crate::engine::{prepare_engine_and_env, KeychainModelRegistrySource, ModelRegistrySource, RunScope};
use crate::error::AppResult;
use crate::flow::TrustedHosts;
use crate::plugins::run_env::RunPluginEnv;
use crate::storage::Database;

use super::super::language::Language;

/// Longest a test run may take, in all.
const TIME_LIMIT: Duration = Duration::from_secs(180);

/// The folder name of a document that is not an agent yet: nobody else's files are below it.
const CHECK_FILES_ID: &str = "agent-check";

/// Most characters of an error the person is shown.
const MAX_ERROR_CHARS: usize = 400;

/// Most times one test run answers an agent step's request to use a tool that asks first: each answer is "no", so the
/// agent goes on from what it has, and a loop of requests cannot keep the run going.
const MAX_DENIED_PAUSES: usize = 5;

/// What an agent step is told when a test run says no to a tool that asks first.
const DENIAL_REASON: &str =
    "This is a test run: nothing is sent or changed. Do not call this tool again; answer from what you have.";

/// The kind of pause an agent step makes before a tool that asks first.
const TOOL_APPROVAL_KIND: &str = "tool_approval";

/// How the run ended.
#[derive(Debug, Clone, PartialEq)]
pub(in crate::agent_builder) enum Ended {
    Succeeded,
    /// A step failed.
    Failed {
        id: String,
        error: String,
    },
    /// An agent step asked to use a tool that needs approval; nothing was done.
    Paused(String),
    /// The run could not start (a plugin is missing, a key is not set, no example file).
    NotRun(String),
}

/// What a run gave.
#[derive(Debug, Clone, PartialEq)]
pub(in crate::agent_builder) struct Execution {
    pub ended: Ended,
    /// Step ids in the order they finished well.
    pub succeeded: Vec<String>,
    /// What each step that finished well gave, by id.
    pub outputs: IndexMap<String, Json>,
    /// Model calls that were really made (steps that report tokens).
    pub model_calls: u32,
    /// The plugins the run needed and this computer does not have (the run did not start).
    pub missing_plugins: Vec<String>,
    /// The tokens of those calls, one entry per step (for what the build spent).
    pub tokens: Vec<crate::agent_builder::build_spend::Tokens>,
    /// The files the run wrote to the agent's output folder (name, bytes), read before the work
    /// folder is removed.
    pub files: Vec<(String, Vec<u8>)>,
    /// What a run that ended well did not finish: items that failed and went on, a step that sends whose failure was
    /// handled ([`crate::run_summary::partial_failures`]).
    pub partial: Vec<crate::run_summary::PartialFailure>,
    /// Tool calls agent steps asked to make and the test run said no to: `(step id, "provider/tool {arguments}")`.
    pub denied_calls: Vec<(String, String)>,
}

/// A run that stopped only because agent steps asked to use tools that ask first.
struct ToolApprovalPause {
    snapshot: Box<graphrt_core::Snapshot>,
    /// The "no" for each step that asked, by node id.
    answers: IndexMap<String, Value>,
    /// The calls asked for, as [`Execution::denied_calls`].
    calls: Vec<(String, String)>,
}

/// The pause as a [`ToolApprovalPause`] when every reason is an agent step's tool approval.
fn tool_approval_pause(
    reasons: &[graphrt_core::event::PauseReason],
    snapshot: Box<graphrt_core::Snapshot>,
) -> Option<ToolApprovalPause> {
    if reasons.is_empty() || reasons.iter().any(|reason| reason.kind != TOOL_APPROVAL_KIND || reason.node_id.is_none())
    {
        return None;
    }
    let mut answers = IndexMap::new();
    let mut calls = Vec::new();
    for reason in reasons {
        let node_id = reason.node_id.clone().unwrap_or_default();
        answers
            .insert(node_id.clone(), Value::from_json(serde_json::json!({"approved": false, "reason": DENIAL_REASON})));
        calls.extend(asked_calls(&reason.data.to_json()).into_iter().map(|call| (node_id.clone(), call)));
    }
    Some(ToolApprovalPause { snapshot, answers, calls })
}

/// `provider/tool {arguments}` of each call a tool approval pause lists (`calls: [{name, provider, tool, arguments}]`).
fn asked_calls(data: &Json) -> Vec<String> {
    let Some(calls) = data.get("calls").and_then(Json::as_array) else { return Vec::new() };
    calls
        .iter()
        .map(|call| {
            let name = match (call.get("provider").and_then(Json::as_str), call.get("tool").and_then(Json::as_str)) {
                (Some(provider), Some(tool)) => format!("{provider}/{tool}"),
                _ => call.get("name").and_then(Json::as_str).unwrap_or("a tool").to_owned(),
            };
            match call.get("arguments") {
                Some(arguments) if !arguments.is_null() => format!("{name} {}", short(&arguments.to_string())),
                _ => name,
            }
        })
        .collect()
}

/// Most files, and most bytes of each, kept from the output folder of a run.
const MAX_OUTPUT_FILES: usize = 20;
const MAX_OUTPUT_FILE_BYTES: u64 = 25 * 1024 * 1024;

/// The files of `folder` (not its sub folders), in name order, within the limits.
fn output_files(folder: &Path) -> Vec<(String, Vec<u8>)> {
    let Ok(entries) = std::fs::read_dir(folder) else { return Vec::new() };
    let mut paths: Vec<_> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_file() && path.metadata().is_ok_and(|meta| meta.len() <= MAX_OUTPUT_FILE_BYTES))
        .collect();
    paths.sort();
    paths
        .into_iter()
        .take(MAX_OUTPUT_FILES)
        .filter_map(|path| {
            let name = path.file_name()?.to_string_lossy().into_owned();
            Some((name, std::fs::read(&path).ok()?))
        })
        .collect()
}

impl Execution {
    fn not_run(reason: impl Into<String>) -> Self {
        Self {
            ended: Ended::NotRun(reason.into()),
            succeeded: Vec::new(),
            outputs: IndexMap::new(),
            model_calls: 0,
            missing_plugins: Vec::new(),
            tokens: Vec::new(),
            files: Vec::new(),
            partial: Vec::new(),
            denied_calls: Vec::new(),
        }
    }

    /// This run (the first part) followed by `rest`, the part after a resume.
    fn followed_by(mut self, rest: Execution) -> Self {
        self.ended = rest.ended;
        self.succeeded.extend(rest.succeeded);
        self.outputs.extend(rest.outputs);
        self.model_calls += rest.model_calls;
        self.tokens.extend(rest.tokens);
        self.partial = rest.partial;
        self.denied_calls.extend(rest.denied_calls);
        self
    }
}

/// The registry of a fixture run: one fixture model under the provider the model steps were given.
#[derive(Debug)]
struct FixtureModels {
    language: Language,
}

impl ModelRegistrySource for FixtureModels {
    fn build_registry(&self, _credentials: &CredentialStore, _db: &Database) -> AppResult<graphrt_llm::ModelRegistry> {
        let mut registry = graphrt_llm::ModelRegistry::new();
        registry.add(FIXTURE_PROVIDER, Arc::new(FixtureModel::new(self.language)));
        Ok(registry)
    }
}

/// Everything a run of `plan` needs from the app.
pub(in crate::agent_builder) struct Setup<'a> {
    pub db: &'a Database,
    /// The person's own keys and secrets (used in [`Mode::Real`] only).
    pub credentials: &'a CredentialStore,
    pub mode: Mode,
    pub trusted_hosts: &'a TrustedHosts,
    /// Example files the agent was built from, given to its `file` inputs in order.
    pub example_paths: &'a [String],
    /// The agent that runs, for the files of its project a real run has in its workspace (`config/markets.csv`).
    /// `None` for a document that is not an agent yet.
    pub agent_id: Option<&'a str>,
    /// The models of a [`Mode::Real`] run when not the person's own (a test of the check against the request).
    pub models: Option<&'a dyn ModelRegistrySource>,
    pub language: Language,
}

/// Runs `plan`. Never panics and never returns an error: what went wrong is in the result.
pub(in crate::agent_builder) async fn execute(plan: &Plan, setup: &Setup<'_>) -> Execution {
    match tokio::time::timeout(TIME_LIMIT, run(plan, setup)).await {
        Ok(execution) => execution,
        Err(_) => Execution::not_run("the test took longer than three minutes"),
    }
}

async fn run(plan: &Plan, setup: &Setup<'_>) -> Execution {
    let mut inputs: IndexMap<String, Value> =
        plan.inputs.iter().map(|(name, value)| (name.clone(), Value::from_json(value.clone()))).collect();
    if plan.file_inputs.len() > setup.example_paths.len() {
        return Execution::not_run(match setup.language {
            Language::Indonesian => {
                "agent ini membaca file, tetapi file contoh yang dipakai saat membangunnya tidak tersedia"
            }
            _ => "this agent reads files, but the example files it was built from are not available",
        });
    }
    // The agent's own folder, as a real run has it: the example files are copied to `uploads/`, the plugins read and save
    // only below it, and the `files` tools of a step work in it (item 378's rerun 8, uc06: a run with no `files` provider
    // failed the check against the request with "unknown tool provider `files`" while the agent itself ran).
    let workspace = match tempfile::tempdir() {
        Ok(workspace) => workspace,
        Err(error) => return Execution::not_run(format!("no room for a work folder ({error})")),
    };
    let agent_files = Arc::new(AgentFiles::new(workspace.path()));
    let file_scope = FileScope::agent(setup.agent_id.unwrap_or(CHECK_FILES_ID));
    let root = match agent_files.agent_folder(setup.agent_id.unwrap_or(CHECK_FILES_ID)) {
        Ok(root) => root,
        Err(error) => return Execution::not_run(format!("no room for a work folder ({error})")),
    };
    let file_access = FileAccess { files: agent_files, scope: file_scope };
    let output = root.join(crate::agent_files::REPORTS_DIR);
    if let Err(error) = std::fs::create_dir_all(root.join("uploads")).and_then(|()| std::fs::create_dir_all(&output)) {
        return Execution::not_run(format!("could not set up a work folder ({error})"));
    }
    // The files of the agent's project a real run has in its workspace (`config/markets.csv`, `config/settings.csv`) are
    // put there by the same function the run uses (`crate::projects::built::config_files_of`). Round 31's check against
    // the request failed its run on a missing file, a failure the person's run never has.
    if let Some(agent_id) = setup.agent_id {
        if let Err(error) = put_rates(setup.db, agent_id, &plan.yaml, &root) {
            return Execution::not_run(format!("could not put the rates file in the work folder ({error})"));
        }
    }
    // Each file input gets the example file it stands for (by name and kind), not the one attached in its place.
    for (name, path) in super::super::input_files::paths_for_inputs(&plan.yaml, &plan.file_inputs, setup.example_paths)
    {
        let source = Path::new(path.trim());
        let Some(file_name) = source.file_name() else { continue };
        if let Err(error) = std::fs::copy(source, root.join("uploads").join(file_name)) {
            return Execution::not_run(format!("could not copy an example file ({error})"));
        }
        inputs.insert(name, Value::from(path.trim().to_owned()));
    }

    // A deck step's template map is an object in the agent's document and a file for a run, below the agent's folder
    // (`deck_map`), as a real run and the trial run of a draft have it. Without it every deck step failed here with
    // "No file at deck-maps/map.yaml" (found by the replay of the check against the request on rounds 31 and 32).
    let yaml = match crate::deck_map::materialize(&plan.yaml, &root) {
        Ok(yaml) => yaml,
        Err(error) => return Execution::not_run(format!("could not write the deck map ({error})")),
    };
    let plugins = crate::agent_files::abilities::local_file_plugins(&yaml);
    // Where a plugin saves is the work folder's `reports/`, whatever the person stored for it: a run that writes files (the
    // check against the request) never writes where the person keeps their own. (`project` wins over a stored setting and
    // names only variables the plugin asks for; the folders it reads from stay the person's to set.)
    let folders = crate::plugins::run_env::folder_defaults(&plugins, &root, &output);
    let saving_here = output_folders_only(&folders, &output);
    let plugin_env = RunPluginEnv { project: saving_here, defaults: folders, ..Default::default() };
    let scope = RunScope {
        agent_id: None,
        trusted_hosts: setup.trusted_hosts,
        files: Some(&file_access),
        plugin_env: Some(&plugin_env),
    };
    let fixture_credentials;
    let fixture_models;
    let (credentials, models): (&CredentialStore, &dyn ModelRegistrySource) = match setup.mode {
        Mode::Real => (setup.credentials, setup.models.unwrap_or(&KeychainModelRegistrySource)),
        Mode::Fixture => {
            fixture_credentials = match fixture_credentials_for(&yaml) {
                Ok(credentials) => credentials,
                Err(error) => return Execution::not_run(error.to_string()),
            };
            fixture_models = FixtureModels { language: setup.language };
            (&fixture_credentials, &fixture_models)
        }
    };
    let (engine, env) = match prepare_engine_and_env(
        &yaml,
        &scope,
        credentials,
        setup.db,
        models,
        graphrt_core::tool::ToolRegistry::new(),
    ) {
        Ok(prepared) => prepared,
        Err(error) => {
            let missing = match &error {
                crate::error::AppError::MissingPlugins(names) => names.clone(),
                _ => Vec::new(),
            };
            return Execution { missing_plugins: missing, ..Execution::not_run(not_run_reason(error)) };
        }
    };
    if let Err(error) = crate::engine::attach_chosen_files(&yaml, &mut inputs) {
        return Execution::not_run(error.to_string());
    }
    let mut run_input = RunInput::new()
        .sys(crate::engine::PROJECT_WORKFLOW_DIR, root.to_string_lossy().as_ref())
        .sys(crate::engine::PROJECT_RUN_DIR, root.to_string_lossy().as_ref());
    run_input.inputs = inputs;
    run_input.env = env;
    let env = run_input.env.clone();
    let (mut execution, mut pause) = collect(engine.run(run_input)).await;
    // An agent step that asks before a tool is told no: nothing is sent or changed, and the run goes on.
    for _ in 0..MAX_DENIED_PAUSES {
        let Some(asked) = pause.take() else { break };
        execution.denied_calls.extend(asked.calls);
        let mut resumed = RunInput::new()
            .sys(crate::engine::PROJECT_WORKFLOW_DIR, root.to_string_lossy().as_ref())
            .sys(crate::engine::PROJECT_RUN_DIR, root.to_string_lossy().as_ref())
            .resume(*asked.snapshot, asked.answers);
        resumed.env = env.clone();
        let (rest, next) = collect(engine.run(resumed)).await;
        execution = execution.followed_by(rest);
        pause = next;
    }
    execution.files = output_files(&output);
    execution
}

/// Of the folder settings `folders` the run gives its plugins, the ones that are where the plugin saves (`output`): the
/// folders it reads from are left out.
pub(super) fn output_folders_only(
    folders: &crate::plugins::run_env::PluginEnv,
    output: &Path,
) -> crate::plugins::run_env::PluginEnv {
    let output = output.to_string_lossy();
    folders
        .iter()
        .filter_map(|(plugin, values)| {
            let saving: std::collections::BTreeMap<String, String> = values
                .iter()
                .filter(|(_, value)| value.as_str() == output)
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            (!saving.is_empty()).then(|| (plugin.clone(), saving))
        })
        .collect()
}

/// Writes the agent's `config/markets.csv` and `config/settings.csv` below `root` when its document reads them and the
/// agent has them: the files a real run has in its workspace, from the same function.
pub(in crate::agent_builder) fn put_rates(
    db: &Database,
    agent_id: &str,
    flow_yaml: &str,
    root: &Path,
) -> std::io::Result<()> {
    for (path, text) in crate::projects::built::config_files_of(db, agent_id, flow_yaml) {
        let target = root.join(path);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(target, text)?;
    }
    Ok(())
}

/// Keys and secrets that exist only for this run: a model key for the fixture provider and a
/// placeholder for every secret the document declares, so nothing real is asked for or used.
fn fixture_credentials_for(flow_yaml: &str) -> AppResult<CredentialStore> {
    let credentials = CredentialStore::in_memory();
    credentials.set_api_key(ModelProvider::Openai, "fixture-key")?;
    for variable in crate::flow::summarize_flow(flow_yaml)?.env {
        credentials.set_workflow_secret(&variable.name, "fixture-secret")?;
    }
    Ok(credentials)
}

fn not_run_reason(error: crate::error::AppError) -> String {
    match error {
        crate::error::AppError::MissingPlugins(names) => {
            format!("{} {} not installed yet", names.join(", "), if names.len() == 1 { "is" } else { "are" })
        }
        crate::error::AppError::MissingCredentials(names) => {
            format!("{names} {} not set up yet", if names.contains(',') { "are" } else { "is" })
        }
        other => other.to_string(),
    }
}

/// What the run gave, and the pause when it stopped only for agent steps' tool approvals.
async fn collect(mut stream: impl futures::Stream<Item = Event> + Unpin) -> (Execution, Option<ToolApprovalPause>) {
    let mut pause = None;
    let mut so_far = Execution::not_run(String::new());
    so_far.ended = Ended::Succeeded;
    let mut failed: Option<(String, String)> = None;
    // The events that tell what an item failed on: a step started, a step failed, an iteration that finished with errors.
    let mut seen: Vec<Json> = Vec::new();
    let ended = loop {
        let Some(event) = stream.next().await else {
            break Ended::NotRun("the run ended without a result".to_owned());
        };
        seen.extend(partial_evidence(&event));
        match event {
            Event::NodeFailed { node_id, error, handled: false, .. } if failed.is_none() => {
                failed = Some((node_id.to_string(), error));
            }
            Event::NodeSucceeded { node_id, outputs: step_outputs, usage, .. } => {
                let given: serde_json::Map<String, Json> =
                    step_outputs.iter().map(|(name, value)| (name.to_owned(), value.to_json())).collect();
                if let Some(usage) = usage.filter(|usage| usage.total_tokens > 0) {
                    so_far.model_calls += 1;
                    so_far.tokens.push(crate::agent_builder::build_spend::Tokens::from(&usage));
                }
                so_far.outputs.insert(node_id.to_string(), Json::Object(given));
                so_far.succeeded.push(node_id.to_string());
            }
            Event::RunSucceeded { .. } => break Ended::Succeeded,
            Event::RunFailed { error, .. } => {
                break match failed {
                    Some((id, error)) => Ended::Failed { id, error: short(&error) },
                    None => Ended::NotRun(short(&error)),
                };
            }
            Event::RunAborted { reason, .. } => break Ended::NotRun(short(&reason.to_string())),
            Event::RunPaused { reasons, snapshot } => {
                pause = tool_approval_pause(&reasons, snapshot);
                break Ended::Paused("a step asked for approval".to_owned());
            }
            _ => {}
        }
    };
    let partial = if ended == Ended::Succeeded { crate::run_summary::partial_failures(&seen) } else { Vec::new() };
    (Execution { ended, partial, ..so_far }, pause)
}

/// The event as JSON when it is one `partial_failures` reads (a step started, a step failed, a step that finished with
/// `errors`); the output of any other step is not kept.
fn partial_evidence(event: &Event) -> Option<Json> {
    let keeps = match event {
        Event::NodeStarted { .. } | Event::NodeFailed { .. } => true,
        Event::NodeSucceeded { outputs, .. } => outputs.contains_key("errors"),
        _ => false,
    };
    keeps.then(|| serde_json::to_value(event).ok()).flatten()
}

/// The error on one line, cut to a short length.
pub(in crate::agent_builder) fn short(error: &str) -> String {
    error.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(MAX_ERROR_CHARS).collect()
}
