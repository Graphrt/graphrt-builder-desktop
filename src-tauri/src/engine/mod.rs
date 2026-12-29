//! Runs agents on the graphrt engine and streams their events to the UI.
//!
//! A run is a task that drives the graphrt event stream, persists its events
//! (`storage::runs`; streamed `node_chunk`s are coalesced first) and emits
//! every event to the frontend as the Tauri event [`RUN_EVENT`]. When graphrt
//! pauses (approval / human input) the snapshot is stored and the task ends;
//! `resume_run` continues it from the snapshot.
//!
//! Layout:
//! - [`RunManager`] (this file): the public start / resume / abort API.
//! - `preparation`: everything checked and built before a run exists
//!   (workflow, credentials, graphrt services, inputs).
//! - `driver`: the task that consumes one graphrt stream and records it.
//! - `chunk_buffer`: combines streamed chunks into few stored rows.
//! - `approval_pauses`: deadlines, timeout actions and tool details added to
//!   stored pause reasons; `approval_expiry`: applies a step's timeout action
//!   once its deadline has passed ([`RunManager::expire_due_approvals`]).
//! - `active_runs`: handles of running tasks and abort requests.
//! - `chosen_files`: files the user picked or dropped for `file` / `file-list`
//!   inputs, and the resolver that reads only those.
//! - [`ModelRegistrySource`]: where model clients come from (keychain in the
//!   app, scripted mock models in tests).
//!
//! Workflow `env.*` values: graphrt never stores them in snapshots, so they
//! must be supplied on every start AND resume. Both paths get them from
//! `preparation::workflow_env`, which currently returns an empty map; a future
//! env/secret provider plugs in there and nowhere else.

mod active_runs;
pub mod agent_tools;
mod approval_expiry;
pub(crate) mod approval_pauses;
mod chosen_files;
mod chunk_buffer;
mod driver;
pub(crate) mod helpers;
mod observed;
mod preparation;
#[cfg(test)]
pub(crate) use preparation::harness_loopback;
pub mod prices;
pub mod spending;
pub mod tauri_sink;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::sync::Arc;

use graphrt_core::{IndexMap, RunInput, Snapshot};
use serde::{Deserialize, Serialize};

use self::active_runs::ActiveRuns;
pub(crate) use self::agent_tools::EngineDependencies;
pub(crate) use self::approval_expiry::spawn_approval_expiry;
use self::approval_pauses::PauseSettings;
pub(crate) use self::chosen_files::{attach_chosen_files, check_chosen_path, MAX_CHOSEN_FILE_BYTES};
use self::chunk_buffer::ChunkBufferLimits;
use self::driver::RunDriver;
pub(crate) use self::helpers::link_helper_agents;
pub(crate) use self::observed::files_were_chosen;
pub(crate) use self::preparation::flow_for_version;
pub(crate) use self::preparation::prepare_engine_and_env;
pub(crate) use self::preparation::RunScope;

/// Whether paths given for `file` / `file-list` inputs become graphrt files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum InputFiles {
    /// Inputs stay plain values (graphrt rejects text given for a file input).
    Refuse,
    /// The user chose the files in the app: check and attach them.
    AttachChosen,
}

/// Where the plugins of one run read and write files (see [`RunManager::run_folders`]).
#[derive(Debug, Default)]
struct RunFolders {
    /// Plugin settings of this run only: an imported project's `plugin_env`, or the agent's
    /// folder for the folder settings of local-file plugins the person left empty (input
    /// folders: the workspace; output folder: its `reports/`).
    plugin_env: RunPluginEnv,
    /// The workspace of an agent made in the app whose steps use local-file plugins: sent as
    /// `sys.workflow_dir` and `sys.run_dir`, so such a plugin's project folder is the workspace.
    agent_folder: Option<std::path::PathBuf>,
}

/// `sys` name of the main workflow's folder (graphrt CLI's `sys.workflow_dir`).
pub(crate) const PROJECT_WORKFLOW_DIR: &str = "workflow_dir";
/// `sys` name of the folder a run starts in (graphrt CLI's `sys.run_dir`).
pub(crate) const PROJECT_RUN_DIR: &str = "run_dir";

/// The app's limits with an imported project's `run` budgets of `graphrt.yaml`: its timeout and
/// step budget replace the app's (the project knows how long its runs take), a token budget
/// only ever lowers the agent's.
fn project_limits(
    mut limits: graphrt_core::engine::Limits,
    budgets: &crate::projects::store::Budgets,
) -> graphrt_core::engine::Limits {
    if let Some(timeout_ms) = budgets.timeout_ms {
        limits.max_duration_ms = Some(timeout_ms);
    }
    if let Some(max_steps) = budgets.max_steps {
        limits.max_steps = max_steps;
    }
    if let Some(tokens) = budgets.max_tokens_per_run {
        limits.max_total_tokens = Some(limits.max_total_tokens.map_or(tokens, |own| own.min(tokens)));
    }
    limits
}

/// Other agents as tools for a workflow of `agent_id` that is not a `RunManager`
/// run (e.g. a chatbot turn); refuses calls back into `agent_id`.
pub(crate) fn agent_tools_for(
    db: Arc<Database>,
    credentials: Arc<CredentialStore>,
    model_source: Arc<dyn ModelRegistrySource>,
    agent_files: Option<Arc<AgentFiles>>,
    agent_id: &str,
) -> graphrt_core::tool::ToolRegistry {
    let dependencies = agent_tools::EngineDependencies {
        db,
        credentials,
        model_source,
        agent_files,
        read_only_memory: false,
        trial: None,
    };
    agent_tools::agent_tool_registry(&dependencies, vec![agent_id.to_owned()])
}
use crate::agent_files::{AgentFiles, FileAccess, FileScope};
use crate::credentials::CredentialStore;
use crate::error::{AppError, AppResult};
use crate::flow::{self, TrustedHosts};
use crate::plugins::run_env::RunPluginEnv;
use crate::recordings::instrument::RecordingPlan;
pub use crate::recordings::RecordingRequest;
use crate::recordings::RecordingStore;
use crate::storage::models::{Run, RunStatus, RunTrigger};
use crate::storage::Database;

/// Name of the Tauri event carrying [`RunEventPayload`].
pub const RUN_EVENT: &str = "run-event";

/// Reason graphrt records on the `run_aborted` event when the user stops a run.
const USER_ABORT_REASON: &str = "Stopped by the user";

/// Sent to the frontend for every graphrt event of a run, and once more when
/// the run's status changes (then `event` is `{"type": "status_changed"}`).
///
/// `seq` is the stored row the event belongs to. Every streamed `node_chunk`
/// is sent live, but chunks are stored coalesced (see `chunk_buffer`): a live
/// chunk carries the seq its combined row gets (or got), so all live chunks
/// of one combined row share a seq, and the row read back later with
/// `list_run_events` holds their concatenated text (plus `coalesced`). This
/// relies on the driver being the only writer of a running run's events; if
/// storing an event fails, later seqs can be off by the failed rows.
/// `status_changed` carries the seq of the latest stored event.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunEventPayload {
    pub run_id: String,
    pub agent_id: String,
    pub seq: i64,
    pub status: RunStatus,
    pub event: serde_json::Value,
}

/// Delivers run events to the UI. The app uses a Tauri emitter; tests collect them.
pub trait RunEventSink: Send + Sync + std::fmt::Debug {
    fn send(&self, payload: RunEventPayload);
}

/// Provides the graphrt model registry for each run.
///
/// The app uses [`KeychainModelRegistrySource`]; tests inject scripted
/// `graphrt_llm::mock::MockModel`s through [`RunManager::with_model_registry_source`].
pub trait ModelRegistrySource: Send + Sync + std::fmt::Debug {
    /// Builds the registry for one run (called on every start and resume).
    ///
    /// # Errors
    /// Any `AppError`; the run is then not started.
    fn build_registry(&self, credentials: &CredentialStore, db: &Database) -> AppResult<graphrt_llm::ModelRegistry>;
}

/// Model clients built from the API keys in the OS keychain.
#[derive(Debug, Default)]
pub struct KeychainModelRegistrySource;

impl ModelRegistrySource for KeychainModelRegistrySource {
    fn build_registry(&self, credentials: &CredentialStore, db: &Database) -> AppResult<graphrt_llm::ModelRegistry> {
        crate::credentials::build_model_registry(credentials, db)
    }
}

/// What a driver needs to enrich the pause reasons it stores.
#[derive(Debug, Clone, Default)]
struct PauseContext {
    settings: Arc<PauseSettings>,
    carried_deadlines: Arc<HashMap<String, String>>,
}

impl PauseContext {
    fn new(flow_yaml: &str, trusted_hosts: &TrustedHosts, carried_deadlines: HashMap<String, String>) -> Self {
        Self {
            settings: Arc::new(PauseSettings::from_flow(flow_yaml, trusted_hosts)),
            carried_deadlines: Arc::new(carried_deadlines),
        }
    }
}

/// Starts, resumes and aborts agent runs. One per app, shared as `Arc<RunManager>`.
#[derive(Debug)]
pub struct RunManager {
    db: Arc<Database>,
    credentials: Arc<CredentialStore>,
    sink: Arc<dyn RunEventSink>,
    model_source: Arc<dyn ModelRegistrySource>,
    /// The agents' file workspaces; `None` gives runs no file tools (some tests).
    agent_files: Option<Arc<AgentFiles>>,
    active_runs: Arc<ActiveRuns>,
    chunk_buffer_limits: ChunkBufferLimits,
    /// Wakes the approval expiry task when a run pauses (it may wait on a new deadline).
    approval_wakeup: Arc<tokio::sync::Notify>,
    /// Where recordings of runs are kept; `None` records and replays nothing (some tests).
    recordings: Option<Arc<RecordingStore>>,
    /// Today, for the closing dates of models (`crate::model_lifecycle::today`).
    today: fn() -> chrono::NaiveDate,
}

fn already_finished(run_id: &str, status: RunStatus) -> AppError {
    AppError::InvalidInput(format!("run {run_id} has already finished ({})", status.as_db_text()))
}

impl RunManager {
    pub fn new(db: Arc<Database>, credentials: Arc<CredentialStore>, sink: Arc<dyn RunEventSink>) -> Self {
        Self {
            db,
            credentials,
            sink,
            model_source: Arc::new(KeychainModelRegistrySource),
            agent_files: None,
            active_runs: Arc::new(ActiveRuns::default()),
            chunk_buffer_limits: ChunkBufferLimits::default(),
            approval_wakeup: Arc::new(tokio::sync::Notify::new()),
            recordings: None,
            today: crate::model_lifecycle::today,
        }
    }

    /// Gives runs the recordings folder: runs can be recorded and replayed (`crate::recordings`).
    pub fn with_recordings(mut self, recordings: Arc<RecordingStore>) -> Self {
        self.recordings = Some(recordings);
        self
    }

    /// The model clients of this computer, as a run gets them.
    ///
    /// # Errors
    /// Whatever building the registry reports.
    pub(crate) fn chat_registry(&self) -> AppResult<graphrt_llm::ModelRegistry> {
        self.model_source.build_registry(&self.credentials, &self.db)
    }

    /// The recordings folder, when runs can be recorded.
    pub(crate) fn recordings(&self) -> Option<&Arc<RecordingStore>> {
        self.recordings.as_ref()
    }

    /// Replaces when buffered `node_chunk` events are stored (tests use tiny limits).
    #[cfg(test)]
    fn with_chunk_buffer_limits(mut self, chunk_buffer_limits: ChunkBufferLimits) -> Self {
        self.chunk_buffer_limits = chunk_buffer_limits;
        self
    }

    /// Replaces where model clients come from (tests use scripted mock models).
    /// The provider-key check in `start_run` / `resume_run` still applies.
    pub fn with_model_registry_source(mut self, model_source: Arc<dyn ModelRegistrySource>) -> Self {
        self.model_source = model_source;
        self
    }

    /// Replaces the day the closing dates of models are compared with (tests set it).
    pub fn with_today(mut self, today: fn() -> chrono::NaiveDate) -> Self {
        self.today = today;
        self
    }

    /// Gives runs the agents' file workspaces (`crate::agent_files`): an agent whose
    /// workflow uses file or image tools gets them over its own workspace.
    pub fn with_agent_files(mut self, agent_files: Arc<AgentFiles>) -> Self {
        self.agent_files = Some(agent_files);
        self
    }

    /// Where the plugins of a top-level run of `agent_id` on `flow_yaml` work: an imported
    /// project's `plugin_env`, or, for an agent made in the app whose steps use plugins that
    /// read and write local files, its workspace (see [`RunFolders`]).
    ///
    /// # Errors
    /// `Internal` when the agent's folder cannot be created.
    fn run_folders(
        &self,
        agent_id: &str,
        flow_yaml: &str,
        project: Option<&crate::projects::ProjectRun>,
    ) -> AppResult<RunFolders> {
        self.put_rates_in_workspace(agent_id, flow_yaml);
        self.run_folders_as_they_are(agent_id, flow_yaml, project, true)
    }

    /// [`Self::run_folders`] that writes nothing in the agent's folder (the test of a cheaper model,
    /// which plays the steps that read and save files from the recording): no file is put there
    /// and no `reports/` folder is made.
    ///
    /// # Errors
    /// `Internal` when the agent's folder cannot be found.
    fn run_folders_read_only(&self, agent_id: &str, flow_yaml: &str) -> AppResult<RunFolders> {
        self.run_folders_as_they_are(agent_id, flow_yaml, None, false)
    }

    fn run_folders_as_they_are(
        &self,
        agent_id: &str,
        flow_yaml: &str,
        project: Option<&crate::projects::ProjectRun>,
        may_write: bool,
    ) -> AppResult<RunFolders> {
        if let Some(project) = project {
            let mut plugin_env = RunPluginEnv { project: project.plugin_env.clone(), ..Default::default() };
            plugin_env.defaults = self.project_folder_defaults(agent_id, flow_yaml, project)?;
            return Ok(RunFolders { plugin_env, agent_folder: None });
        }
        let plugins = crate::agent_files::abilities::file_reading_plugins(flow_yaml);
        let Some(files) = self.agent_files.as_ref().filter(|_| !plugins.is_empty()) else {
            return Ok(RunFolders::default());
        };
        let plugins: Vec<&str> = plugins.iter().map(String::as_str).collect();
        let root = files.agent_folder(agent_id)?;
        let output = root.join(crate::agent_files::REPORTS_DIR);
        let defaults = crate::plugins::run_env::folder_defaults(&plugins, &root, &output);
        let output_text = output.to_string_lossy();
        if may_write && defaults.values().flat_map(|values| values.values()).any(|value| *value == output_text) {
            std::fs::create_dir_all(&output)
                .map_err(|error| AppError::Internal(format!("could not create the agent's reports folder: {error}")))?;
        }
        Ok(RunFolders { plugin_env: RunPluginEnv { defaults, ..Default::default() }, agent_folder: Some(root) })
    }

    /// A report that converts money reads `config/markets.csv` as a table of its `duckdb.query` step, and a plugin reads
    /// below the agent's workspace, not the project folder the builder made: the file of the folder (the person's own
    /// edits included, else the text the builder kept for an agent that is one document) is put in the workspace before the run. A failure is logged: the
    /// query then stops with the plugin's own words about the missing file.
    fn put_rates_in_workspace(&self, agent_id: &str, flow_yaml: &str) {
        use crate::agent_builder::{markets, settings_table};
        for (path, reads) in [
            (markets::PATH, markets::reads_file(flow_yaml)),
            (settings_table::PATH, settings_table::reads_file(flow_yaml)),
        ] {
            let Some(files) = self.agent_files.as_ref().filter(|_| reads) else { continue };
            let copied = (|| -> AppResult<bool> {
                // The file of the project folder (the person's own edits included), else the text the builder made and
                // kept: an agent that is one document has no folder (item 378's rerun 8, uc07: the file was only kept).
                let text = if path == markets::PATH {
                    crate::projects::built::rates_text(&self.db, agent_id)?
                } else {
                    crate::projects::built::settings_text(&self.db, agent_id)?
                };
                let Some(text) = text else { return Ok(false) };
                let target = files.agent_folder(agent_id)?.join(path);
                if let Some(parent) = target.parent() {
                    std::fs::create_dir_all(parent).map_err(|error| AppError::Internal(error.to_string()))?;
                }
                std::fs::write(&target, text).map_err(|error| AppError::Internal(error.to_string()))?;
                Ok(true)
            })();
            if let Err(error) = copied {
                log::warn!("agent {agent_id}: the file {path} could not be put in the run's folder: {error}");
            }
        }
    }

    /// The folder settings of the plugins of an imported project that work on files of its folder
    /// (`agent_files::abilities::file_reading_plugins` of the main workflow and the workflows it
    /// runs, as for an agent made in the app: `document-templates` too) that its `plugin_env`
    /// and the person's plugin settings leave empty (Graphrt Studio drops `plugin_env`): the
    /// project folder for reading, its `reports/` for saving. Only for a project the app
    /// unpacked from a zip or a GitHub link: its workspace is then the project folder
    /// ([`AgentFiles::use_project_folder`]), so a file a person gives the run (`uploads/<name>`)
    /// and a file a plugin saves are next to the project's own files and are files of the run.
    ///
    /// # Errors
    /// `Internal` when the workspace cannot be linked or its `reports/` folder made.
    fn project_folder_defaults(
        &self,
        agent_id: &str,
        flow_yaml: &str,
        project: &crate::projects::ProjectRun,
    ) -> AppResult<crate::plugins::run_env::PluginEnv> {
        let mut plugins = crate::agent_files::abilities::file_reading_plugins(flow_yaml);
        for (_, linked) in &project.linked {
            for plugin in crate::agent_files::abilities::file_reading_plugins(linked) {
                if !plugins.contains(&plugin) {
                    plugins.push(plugin);
                }
            }
        }
        let Some(files) = self.agent_files.as_ref().filter(|_| !plugins.is_empty()) else {
            return Ok(Default::default());
        };
        let plugins: Vec<&str> = plugins.iter().map(String::as_str).collect();
        // A run working now keeps the files it was given where they are (a paused one opens them again).
        let runs_going = self.db.has_running_run_of(agent_id)?;
        if !files.use_project_folder(agent_id, &project.run_dir, runs_going)? {
            return Ok(Default::default());
        }
        let root = files.agent_folder(agent_id)?;
        let output = root.join(crate::agent_files::REPORTS_DIR);
        let defaults = crate::plugins::run_env::folder_defaults(&plugins, &root, &output);
        let output_text = output.to_string_lossy();
        if defaults.values().flat_map(|values| values.values()).any(|value| *value == output_text) {
            std::fs::create_dir_all(&output).map_err(|error| {
                AppError::Internal(format!("could not create the project's reports folder: {error}"))
            })?;
        }
        Ok(defaults)
    }

    /// The engine of a top-level run of `agent` on `flow_yaml`, its helper agents linked, and
    /// for an imported agent the workflows of its project and the project's budgets.
    // One argument per thing the engine is made from; grouping them would only move the list.
    #[allow(clippy::too_many_arguments)]
    fn engine_for(
        &self,
        agent: &crate::storage::models::Agent,
        flow_yaml: &str,
        trusted_hosts: &TrustedHosts,
        tools: graphrt_core::tool::ToolRegistry,
        project: Option<&crate::projects::ProjectRun>,
        plugin_env: &RunPluginEnv,
        recording: Option<&RecordingPlan>,
    ) -> AppResult<graphrt_core::Engine> {
        let files = self.file_access(&agent.id);
        let scope = preparation::RunScope {
            agent_id: Some(&agent.id),
            trusted_hosts,
            files: files.as_ref(),
            plugin_env: Some(plugin_env),
        };
        let engine = preparation::build_engine_recorded(
            flow_yaml,
            &scope,
            &self.credentials,
            &self.db,
            &*self.model_source,
            tools,
            recording,
        )?;
        // In the test of a cheaper model the helper agents stop the test before their first step.
        let dependencies = agent_tools::EngineDependencies {
            trial: recording.filter(|plan| plan.trial.is_some()).cloned(),
            ..self.engine_dependencies()
        };
        let Some(project) = project else {
            return helpers::link_helper_agents(engine, flow_yaml, &dependencies);
        };
        let mut linked = IndexMap::new();
        for (name, workflow_yaml) in &project.linked {
            let (child, env) = preparation::prepare_engine_and_env(
                workflow_yaml,
                &scope,
                &self.credentials,
                &self.db,
                &*self.model_source,
                self.agent_tools(&agent.id),
            )
            .map_err(|error| AppError::InvalidInput(format!("the workflow {name} of this project: {error}")))?;
            let link = graphrt_core::engine::LinkedWorkflow::new(child.graph().clone())
                .with_env(env)
                .with_services(child.services().clone());
            link.check().map_err(|why| AppError::InvalidInput(format!("the workflow {name} cannot be run: {why}")))?;
            linked.insert(name.clone(), link);
        }
        let limits = project_limits(engine.limits().clone(), &project.budgets);
        let engine = engine.with_limits(limits);
        helpers::link_helper_agents_with(engine, flow_yaml, &dependencies, linked)
    }

    fn engine_dependencies(&self) -> agent_tools::EngineDependencies {
        agent_tools::EngineDependencies {
            db: self.db.clone(),
            credentials: self.credentials.clone(),
            model_source: self.model_source.clone(),
            agent_files: self.agent_files.clone(),
            read_only_memory: false,
            trial: None,
        }
    }

    /// Whose files a top-level run of `agent_id` may use.
    fn file_access(&self, agent_id: &str) -> Option<FileAccess> {
        self.agent_files.clone().map(|files| FileAccess { files, scope: FileScope::agent(agent_id) })
    }

    /// Starts the agent's current version with workflow inputs (JSON object) and
    /// returns the run right away (status `Running`); events follow on the sink.
    ///
    /// # Errors
    /// - `NotFound` when the agent does not exist.
    /// - `InvalidInput` / `Workflow` when the flow does not compile or `inputs` is not an object.
    /// - `MissingPlugins` when the flow uses plugins that are not installed
    ///   (drafts may use catalog plugins); no run is recorded.
    /// - `MissingCredentials` when a model provider used by the flow has no key,
    ///   or an `env.*` value it declares has neither a stored value nor a default;
    ///   no run is recorded in that case.
    pub async fn start_run(&self, agent_id: &str, trigger: RunTrigger, inputs: serde_json::Value) -> AppResult<Run> {
        self.start_run_inner(agent_id, trigger, inputs, InputFiles::Refuse).await
    }

    /// [`Self::start_run`] for inputs the user gave in the app (the Test form,
    /// Run now, Run again): paths given for `file` / `file-list` inputs become
    /// graphrt files the run can read. Other callers (schedules, chains) pass
    /// inputs that may come from model output, so they never get this.
    ///
    /// # Errors
    /// As [`Self::start_run`], plus `InvalidInput` naming the input when a chosen
    /// path is not an existing file of at most 50 MB.
    pub async fn start_run_with_chosen_files(
        &self,
        agent_id: &str,
        trigger: RunTrigger,
        inputs: serde_json::Value,
    ) -> AppResult<Run> {
        self.start_run_inner(agent_id, trigger, inputs, InputFiles::AttachChosen).await
    }

    /// [`Self::start_run_with_chosen_files`] that also decides about the recording of the run:
    /// kept (`Record`), or served from the recording of an earlier run (`Replay`: the same
    /// answers and no model call, on the version of the agent that run used).
    ///
    /// # Errors
    /// As [`Self::start_run_with_chosen_files`], plus `NotFound` for a replay of a run without a
    /// recording.
    pub async fn start_run_recorded(
        &self,
        agent_id: &str,
        trigger: RunTrigger,
        inputs: serde_json::Value,
        recording: RecordingRequest,
    ) -> AppResult<Run> {
        self.start_run_with(agent_id, trigger, inputs, InputFiles::AttachChosen, recording, false).await
    }

    /// [`Self::start_run_with_chosen_files`] for a test the person watches: every `browser-automation.open`
    /// step of the run opens a visible window and frames what is done in it (`headed`, `highlight`), in a
    /// copy of the workflow used for this run only. The caller checks that the plugin can (see
    /// `browser_recorder::version`).
    ///
    /// # Errors
    /// As [`Self::start_run_with_chosen_files`].
    pub async fn start_run_watched(
        &self,
        agent_id: &str,
        trigger: RunTrigger,
        inputs: serde_json::Value,
    ) -> AppResult<Run> {
        self.start_run_with(agent_id, trigger, inputs, InputFiles::AttachChosen, RecordingRequest::FollowSetting, true)
            .await
    }

    async fn start_run_inner(
        &self,
        agent_id: &str,
        trigger: RunTrigger,
        inputs: serde_json::Value,
        input_files: InputFiles,
    ) -> AppResult<Run> {
        self.start_run_with(agent_id, trigger, inputs, input_files, RecordingRequest::FollowSetting, false).await
    }

    /// The agent, its project, the flow and the version a run starts on: the current ones, or
    /// for a replay those of the run it replays.
    fn flow_to_start(
        &self,
        agent_id: &str,
        recording: &RecordingRequest,
    ) -> AppResult<(crate::storage::models::Agent, Option<crate::projects::ProjectRun>, String, i64)> {
        let agent = self.db.get_agent(agent_id)?;
        match recording {
            RecordingRequest::Replay { source_run_id } => {
                let source = self.db.get_run(source_run_id)?;
                if source.agent_id != agent_id {
                    return Err(AppError::InvalidInput("that recording belongs to another agent".into()));
                }
                let flow_yaml = preparation::flow_for_version(&self.db, &agent, source.agent_version)?;
                let project = crate::projects::run_for_version(&self.db, &agent.id, source.agent_version)?;
                Ok((agent, project, flow_yaml, source.agent_version))
            }
            _ => {
                // An imported agent reads its project folder first (a changed file becomes a new version).
                let (agent, project) = crate::projects::prepare_run(&self.db, agent)?;
                let (flow_yaml, version) = (agent.flow_yaml.clone(), agent.current_version);
                Ok((agent, project, flow_yaml, version))
            }
        }
    }

    async fn start_run_with(
        &self,
        agent_id: &str,
        trigger: RunTrigger,
        inputs: serde_json::Value,
        input_files: InputFiles,
        recording: RecordingRequest,
        watch: bool,
    ) -> AppResult<Run> {
        let (agent, project, agent_flow, agent_version) = self.flow_to_start(agent_id, &recording)?;
        let tools = self.agent_tools(&agent.id);
        let trusted_hosts = self.db.trusted_lookup_hosts(&agent.id)?;
        let mut folders = self.run_folders(&agent.id, &agent_flow, project.as_ref())?;
        // A template map kept in the document is a file the deck step reads: written to the agent's folder.
        let mut flow_to_run = match &folders.agent_folder {
            Some(folder) => crate::deck_map::materialize(&agent_flow, folder)?,
            None => agent_flow.clone(),
        };
        // A test the person watches: a visible, framed browser window, on a process that knows the screen.
        if watch {
            flow_to_run = crate::browser_recorder::watch::watch_copy(&flow_to_run)?;
            folders.plugin_env.windows.insert(crate::browser_recorder::PLUGIN.to_owned());
        }
        // The run's id is its recording's name, so the recording is opened once the run exists;
        // a replay is served from the recording of the run it replays.
        let secrets = self.recording_secrets(&agent_flow);
        let wants_record = match &recording {
            RecordingRequest::Record => true,
            RecordingRequest::FollowSetting => crate::recordings::records_runs(&self.db),
            RecordingRequest::Replay { .. } => false,
        } && self.recordings.is_some();
        let replay_plan = match (&recording, &self.recordings) {
            (RecordingRequest::Replay { source_run_id }, Some(store)) => {
                Some(RecordingPlan::new(store.begin_replay(source_run_id, secrets.clone())?))
            }
            (RecordingRequest::Replay { .. }, None) => {
                return Err(AppError::InvalidInput("recordings are not available here".into()));
            }
            _ => None,
        };
        let run_id_for_record = wants_record.then(|| uuid::Uuid::new_v4().to_string());
        let record_plan = match (&run_id_for_record, &self.recordings) {
            (Some(run_id), Some(store)) => Some(RecordingPlan::new(store.begin_record(run_id, secrets)?)),
            _ => None,
        };
        let plan = replay_plan.as_ref().or(record_plan.as_ref());
        self.remember_router_prices(&flow_to_run).await;
        let engine =
            self.engine_for(&agent, &flow_to_run, &trusted_hosts, tools, project.as_ref(), &folders.plugin_env, plan)?;
        let mut run_input = RunInput::new();
        // Like `graphrt run`: plugins read paths relative to the workflow's folder. An agent
        // made in the app has its workspace as its project folder.
        let workflow_and_run_dir = match (&project, &folders.agent_folder) {
            (Some(project), _) => Some((project.workflow_dir.clone(), project.run_dir.clone())),
            (None, Some(folder)) => Some((folder.clone(), folder.clone())),
            (None, None) => None,
        };
        if let Some((workflow_dir, run_dir)) = workflow_and_run_dir {
            run_input = run_input
                .sys(PROJECT_WORKFLOW_DIR, workflow_dir.to_string_lossy().as_ref())
                .sys(PROJECT_RUN_DIR, run_dir.to_string_lossy().as_ref());
        }
        // Runs started in the app are the owner's: an agent that remembers people keeps
        // what they say under the owner (schedules and chains run for nobody in particular).
        if matches!(trigger, RunTrigger::Test | RunTrigger::Manual) {
            run_input = run_input
                .sys("user_id", crate::memory::APP_USER)
                .sys(graphrt_core::memory::USER_SOURCE_VAR, crate::memory::USER_SOURCE);
        }
        let stored_inputs = inputs.clone();
        run_input.inputs = preparation::json_object_to_value_map(inputs, "run inputs")?;
        if input_files == InputFiles::AttachChosen {
            chosen_files::attach_chosen_files(&agent_flow, &mut run_input.inputs)?;
            // File tools read only the agent's workspace: the chosen files are copied there.
            if let Some(access) = self.file_access(&agent.id) {
                chosen_files::copy_file_inputs_to_workspace(&access, &agent_flow, &mut run_input.inputs).await?;
            }
        }
        run_input.env = preparation::workflow_env(&agent_flow, &self.credentials)?;

        let run = self.db.insert_run(agent_id, agent_version, trigger)?;
        // A recording is named after its run. The id was chosen before the run existed (the
        // engine needs the session), so the file is renamed to the run's own id.
        if let (Some(from), Some(store)) = (&run_id_for_record, &self.recordings) {
            if let Err(error) = store.link(from, &run.id) {
                log::warn!("could not name the recording of run {}: {error}", run.id);
            }
        }
        if let (RecordingRequest::Replay { source_run_id }, Some(store)) = (&recording, &self.recordings) {
            if let Err(error) = store.mark_replay(&run.id, source_run_id) {
                log::warn!("could not note that run {} replays {source_run_id}: {error}", run.id);
            }
        }
        // Kept only to prefill the next run; a failure must not stop this one.
        if let Err(error) = self.db.save_run_inputs(&run.id, &stored_inputs) {
            log::warn!("could not store the inputs of run {}: {error}", run.id);
        }
        self.driver_for(&run).send_status(&run.id, RunStatus::Running);
        let pause_context = PauseContext::new(&agent_flow, &trusted_hosts, HashMap::new());
        self.spawn_driver(&run, engine.run(run_input), pause_context)?;
        Ok(run)
    }

    /// Gives the Graphrt Credit models of `flow_yaml` and of its helper agents their price from the router
    /// (`/estimate`, the way a deploy does), so a spending limit per run counts them: without a price graphrt
    /// stops the step with `price_missing`. The prices are kept for the process, so the router is asked once per
    /// model. A router that cannot be asked leaves the model unpriced, and the run says so.
    async fn remember_router_prices(&self, flow_yaml: &str) {
        let flows = self.flows_with_helpers(flow_yaml);
        if let Err(error) = crate::cost::router::remember_router_prices_for(&self.db, &self.credentials, &flows).await {
            log::warn!("Graphrt Credit prices for a run: {error}");
        }
    }

    /// `flow_yaml` and the workflows of the helper agents it lists, and they list in turn (at most
    /// [`helpers::MAX_LINKED_AGENTS`]). A helper that cannot be read is left out: linking it reports why.
    fn flows_with_helpers(&self, flow_yaml: &str) -> Vec<String> {
        let mut flows = vec![flow_yaml.to_owned()];
        let mut seen: Vec<String> = Vec::new();
        let mut queue: Vec<String> = crate::agent_graph::abilities::listed_helpers(flow_yaml).unwrap_or_default();
        while let Some(helper_id) = queue.pop() {
            if seen.contains(&helper_id) || seen.len() >= helpers::MAX_LINKED_AGENTS {
                continue;
            }
            seen.push(helper_id.clone());
            if let Ok(helper) = self.db.get_agent(&helper_id) {
                queue.extend(crate::agent_graph::abilities::listed_helpers(&helper.flow_yaml).unwrap_or_default());
                flows.push(helper.flow_yaml);
            }
        }
        flows
    }

    /// The recording a resumed run goes on with: a replay is served from its source again, a
    /// recorded run appends to its file.
    fn plan_for_resume(&self, run_id: &str, flow_yaml: &str) -> AppResult<Option<RecordingPlan>> {
        let Some(store) = &self.recordings else { return Ok(None) };
        let secrets = self.recording_secrets(flow_yaml);
        if let Some(source) = store.replay_of(run_id) {
            return Ok(Some(RecordingPlan::new(store.begin_replay(&source, secrets)?)));
        }
        if store.has(run_id) {
            return Ok(Some(RecordingPlan::new(store.begin_append(run_id, secrets)?)));
        }
        Ok(None)
    }

    /// [`Self::recording_secrets`] for the commands.
    pub(crate) fn recording_secrets_for(&self, flow_yaml: &str) -> Vec<String> {
        self.recording_secrets(flow_yaml)
    }

    /// Values of the secrets this computer keeps for the flow, to keep out of a recording.
    fn recording_secrets(&self, flow_yaml: &str) -> Vec<String> {
        let Ok(summary) = flow::summarize_flow(flow_yaml) else { return Vec::new() };
        summary
            .env
            .iter()
            .filter_map(|variable| self.credentials.read_workflow_secret(&variable.name).ok().flatten())
            .collect()
    }

    /// Resumes a paused run. `node_inputs` maps the paused node id to the user's
    /// answer, e.g. `{"approve_message": {"action": "approve", "values": {"message": "..."}}}`.
    ///
    /// The run resumes on the agent version it started with, even if the agent
    /// was edited meanwhile (graphrt rejects snapshots from a different graph).
    ///
    /// # Errors
    /// - `NotFound` for an unknown run, or when its agent version no longer exists.
    /// - `InvalidInput` when the run is not paused or `node_inputs` is not an object.
    /// - `MissingCredentials` when a model provider used by the flow has no key.
    /// - `PluginStepsGone` when an installed plugin's version no longer has a step the run uses
    ///   (it was updated while the run waited); `MissingPlugins` when a plugin is not installed.
    ///   The run stays paused.
    pub async fn resume_run(&self, run_id: &str, node_inputs: serde_json::Value) -> AppResult<Run> {
        let run = self.db.get_run(run_id)?;
        if run.status != RunStatus::Paused {
            return Err(AppError::InvalidInput(format!("run {run_id} is not paused")));
        }
        let agent = self.db.get_agent(&run.agent_id)?;
        let flow_yaml = preparation::flow_for_version(&self.db, &agent, run.agent_version)?;
        // A plugin updated while the run waited may have dropped a step the run uses: say so, not
        // "not installed" (a plugin that really is not installed is told by the build below).
        let gone = crate::plugins::active::gone_steps(&flow_yaml);
        if !gone.is_empty() {
            return Err(AppError::PluginStepsGone(gone));
        }
        let tools = self.agent_tools(&agent.id);
        let trusted_hosts = self.db.trusted_lookup_hosts(&agent.id)?;
        let project = crate::projects::run_for_version(&self.db, &agent.id, run.agent_version)?;
        let folders = self.run_folders(&agent.id, &flow_yaml, project.as_ref())?;
        let flow_to_run = match &folders.agent_folder {
            Some(folder) => crate::deck_map::materialize(&flow_yaml, folder)?,
            None => flow_yaml.clone(),
        };
        // The rest of a recorded run goes into its recording; a replay goes on from its source.
        let resume_plan = self.plan_for_resume(run_id, &flow_yaml)?;
        // After a restart the prices of Graphrt Credit models are gone: asked again.
        self.remember_router_prices(&flow_to_run).await;
        let engine = self.engine_for(
            &agent,
            &flow_to_run,
            &trusted_hosts,
            tools,
            project.as_ref(),
            &folders.plugin_env,
            resume_plan.as_ref(),
        )?;
        let snapshot = Snapshot::from_json(&self.db.get_run_snapshot(run_id)?)?;
        // After a restart the allow-list is empty: the files the run started with are readable again.
        if let Ok(Some(stored_inputs)) = self.db.get_run_inputs(run_id) {
            chosen_files::remember_stored_file_inputs(&flow_yaml, stored_inputs);
        }
        let resume_inputs = preparation::json_object_to_value_map(node_inputs, "node inputs")?;
        let mut run_input = RunInput::new().resume(snapshot, resume_inputs);
        run_input.env = preparation::workflow_env(&flow_yaml, &self.credentials)?;

        // Validates the Paused → Running transition atomically, so two
        // concurrent resumes cannot both start a task.
        self.db.mark_run_resumed(run_id)?;
        self.driver_for(&run).send_status(run_id, RunStatus::Running);
        let carried = approval_pauses::carried_deadlines(run.pause_reasons.as_ref());
        self.spawn_driver(&run, engine.run(run_input), PauseContext::new(&flow_yaml, &trusted_hosts, carried))?;
        self.db.get_run(run_id)
    }

    /// Stops a running or paused run (status `Aborted`).
    ///
    /// A running run is aborted through its graphrt handle and its task records
    /// whatever terminal event graphrt then emits; a paused run (no task) is
    /// finished directly.
    ///
    /// # Abort racing the end of a run
    /// The run's status and its event log must agree, so the outcome graphrt
    /// reports wins over an abort requested at the same moment:
    /// - A task keeps its handle registered until it has stored the terminal
    ///   event AND the status it implies. An abort meanwhile only signals
    ///   graphrt (a no-op once graphrt has finished) and flags the request; a
    ///   `run_succeeded` / `run_failed` is still recorded as `Succeeded` /
    ///   `Failed`, never `Aborted`.
    /// - If graphrt paused instead, the task honours the flagged request after
    ///   storing the pause: `Paused → Aborted`, as when aborting a paused run.
    /// - With no registered task, the run is finished here. That is refused
    ///   ("already finished") when the task stored a terminal status first,
    ///   since storage never changes a terminal run. A task that has not
    ///   registered yet (start / resume in progress) finds the remembered abort
    ///   when it registers and aborts graphrt, so its log ends with `run_aborted`.
    ///
    /// # Errors
    /// - `NotFound` for an unknown run.
    /// - `InvalidInput` when the run has already finished.
    pub fn abort_run(&self, run_id: &str) -> AppResult<()> {
        let run = self.db.get_run(run_id)?;
        match run.status {
            RunStatus::Running => {
                if self.active_runs.request_abort(run_id)? {
                    return Ok(());
                }
                let finished = self.finish_aborted(&run);
                if finished.is_err() {
                    self.active_runs.cancel_pending_abort(run_id);
                }
                finished.map_err(|error| self.already_finished_error(run_id).unwrap_or(error))
            }
            RunStatus::Paused => self.finish_aborted(&run),
            finished => Err(already_finished(run_id, finished)),
        }
    }

    /// The "already finished" error when the run has reached a terminal status.
    fn already_finished_error(&self, run_id: &str) -> Option<AppError> {
        match self.db.get_run(run_id).ok()?.status {
            RunStatus::Running | RunStatus::Paused => None,
            finished => Some(already_finished(run_id, finished)),
        }
    }

    /// Tool registry for a top-level run of `agent_id`: other agents as tools.
    fn agent_tools(&self, agent_id: &str) -> graphrt_core::tool::ToolRegistry {
        agent_tools::agent_tool_registry(&self.engine_dependencies(), vec![agent_id.to_owned()])
    }

    fn finish_aborted(&self, run: &Run) -> AppResult<()> {
        self.db.finish_run(&run.id, RunStatus::Aborted, None, None)?;
        self.driver_for(run).send_status(&run.id, RunStatus::Aborted);
        Ok(())
    }

    fn driver_for(&self, run: &Run) -> RunDriver {
        self.driver_with(run, PauseContext::default())
    }

    fn driver_with(&self, run: &Run, pause_context: PauseContext) -> RunDriver {
        RunDriver {
            db: self.db.clone(),
            sink: self.sink.clone(),
            active_runs: self.active_runs.clone(),
            agent_id: run.agent_id.clone(),
            trigger: run.trigger,
            chunk_buffer_limits: self.chunk_buffer_limits,
            pause_settings: pause_context.settings,
            carried_deadlines: pause_context.carried_deadlines,
            approval_wakeup: self.approval_wakeup.clone(),
            today: self.today,
        }
    }

    /// Registers the stream's handle and spawns the task driving it.
    ///
    /// If registration fails the run is marked failed, so it never stays `Running`.
    fn spawn_driver(&self, run: &Run, stream: graphrt_core::RunStream, pause_context: PauseContext) -> AppResult<()> {
        let driver = self.driver_with(run, pause_context);
        let drive_id = match self.active_runs.register(&run.id, stream.handle()) {
            Ok(drive_id) => drive_id,
            Err(error) => {
                driver.fail_run(&run.id, &format!("could not start the run: {error}"));
                return Err(error);
            }
        };
        let run_id = run.id.clone();
        crate::host::spawn(async move { driver.drive(run_id, drive_id, stream).await });
        Ok(())
    }
}
