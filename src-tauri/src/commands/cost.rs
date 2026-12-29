//! What a run costs and where a cheaper model will do: see [`crate::cost`].

use crate::host::State;

use crate::agent_graph::closing_models::{self, ClosingModel};
use crate::agent_graph::model_fit::FitChange;
use crate::agent_graph::node_models::{with_models, ModelSwitch};
use crate::cost::estimate::{self, CostEstimate};
use crate::cost::router::RouterPrices;
use crate::cost::savings::{self, SavingsAdvice, SavingsPlan, Trial};
use crate::error::{AppError, AppResult};
use crate::state::AppState;
use crate::storage::models::Agent;

const MAX_NAME_CHARS: usize = 120;

fn recording_text(state: &AppState, run_id: &str) -> AppResult<Option<String>> {
    if !state.recordings.has(run_id) {
        return Ok(None);
    }
    std::fs::read_to_string(state.recordings.file_for(run_id)?)
        .map(Some)
        .map_err(|error| AppError::Internal(format!("could not read the recording: {error}")))
}

/// What one run of the agent is expected to cost, in rupiah: from the tokens of `runId` when that
/// run has a recording, else from the agent's own document (rougher).
#[crate::host::command]
pub async fn estimate_agent_cost(
    state: State<'_, AppState>,
    agent_id: String,
    run_id: Option<String>,
    model: Option<String>,
) -> AppResult<CostEstimate> {
    let agent = state.db.get_agent(&agent_id)?;
    let recording = match &run_id {
        Some(run_id) => recording_text(&state, run_id)?,
        None => None,
    };
    let prices = RouterPrices::connect(&state.db, &state.credentials).await?;
    estimate::estimate(&prices, &agent.flow_yaml, recording.as_deref(), model.as_deref()).await
}

/// The cheaper models worth trying on a recorded run, and what trying them costs. Nothing runs.
#[crate::host::command]
pub async fn get_savings_plan(state: State<'_, AppState>, run_id: String) -> AppResult<SavingsPlan> {
    let text =
        recording_text(&state, &run_id)?.ok_or_else(|| AppError::NotFound(format!("a recording of run {run_id}")))?;
    let prices = RouterPrices::connect(&state.db, &state.credentials).await?;
    savings::plan(&prices, &run_id, &text, savings::DEFAULT_MAX_TEST_COST_IDR, savings::DEFAULT_MAX_CANDIDATES).await
}

/// Tries the recorded run on the chosen cheaper models and says which steps to move. This calls
/// those models for real (nothing else: every other step is played from the recording or not
/// run, see `recordings::trial`), costs about what the plan said and sends the answers to the
/// Graphrt router: the screen says so and asks every time, and `consent` is that answer. It is required,
/// so a caller that does not send it is refused before anything runs.
#[crate::host::command]
pub async fn try_cheaper_models(
    state: State<'_, AppState>,
    run_id: String,
    models: Vec<String>,
    consent: bool,
) -> AppResult<SavingsAdvice> {
    if !consent {
        return Err(savings::without_consent());
    }
    let run = state.db.get_run(&run_id)?;
    let agent = state.db.get_agent(&run.agent_id)?;
    let flow_yaml = crate::engine::flow_for_version(&state.db, &agent, run.agent_version)?;
    let inputs = state.db.get_run_inputs(&run_id)?.unwrap_or_else(|| serde_json::json!({}));
    let prices = RouterPrices::connect(&state.db, &state.credentials).await?;
    let secrets = state.runs.recording_secrets_for(&flow_yaml);
    let trial = Trial {
        prices: &prices,
        runs: &state.runs,
        store: &state.recordings,
        agent: &agent,
        flow_yaml: &flow_yaml,
        run_id: &run_id,
        inputs,
        files_chosen: crate::engine::files_were_chosen(&state.db, &run_id, &flow_yaml)?,
        secrets,
        as_person: matches!(
            run.trigger,
            crate::storage::models::RunTrigger::Test | crate::storage::models::RunTrigger::Manual
        ),
        recorded_failures: savings::recorded_failures(&state.db, &run_id),
    };
    savings::try_models(trial, &models, consent).await
}

/// One step to move to another model, as the advice said.
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StepModelChange {
    pub step: String,
    pub provider: String,
    pub model: String,
}

fn checked(name: &str, what: &str) -> AppResult<String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME_CHARS || name.chars().any(char::is_control) {
        return Err(AppError::InvalidInput(format!("the {what} is not valid")));
    }
    Ok(name.to_owned())
}

/// Moves steps of the agent to the models the advice named, as a new version of the agent (the
/// old one stays in the version history). The change is made on the agent's current version.
#[crate::host::command]
pub fn apply_model_changes(
    state: State<'_, AppState>,
    agent_id: String,
    changes: Vec<StepModelChange>,
) -> AppResult<Agent> {
    if changes.is_empty() {
        return Err(AppError::InvalidInput("choose at least one step to move".into()));
    }
    // A chat change running now would save its document over this one when it ends.
    if crate::agent_builder::edit_lock::is_builder_editing(&agent_id) {
        return Err(AppError::BuilderBusy);
    }
    let agent = state.db.get_agent(&agent_id)?;
    let (base_version, flow_yaml) = (agent.current_version, agent.flow_yaml.clone());
    let switches = changes
        .iter()
        .map(|change| {
            Ok(ModelSwitch {
                node_id: checked(&change.step, "step")?,
                provider: checked(&change.provider, "provider")?,
                model: checked(&change.model, "model")?,
            })
        })
        .collect::<AppResult<Vec<_>>>()?;
    let changed = with_models(&flow_yaml, &switches)?;
    crate::flow::compile_flow(&changed)?;
    let summary = match switches.as_slice() {
        [one] => format!("Moved {} to {} to save money", one.node_id, one.model),
        many => format!("Moved {} steps to cheaper models to save money", many.len()),
    };
    state.db.update_agent_flow_from_version(&agent_id, base_version, &changed, &summary)
}

/// A workflow of an imported project that names listed models. The switch cannot write the project's files.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectWorkflowClosing {
    pub workflow: String,
    pub models: Vec<ClosingModel>,
}

/// The files of an imported project the switch cannot leave as they are: the folder wins over the app's copy
/// when a file in it changes.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectFiles {
    /// The person lets the app write the folder: the switch writes the main workflow there too.
    pub writes_folder: bool,
    /// The main workflow, relative to the project folder.
    pub main_file: String,
    /// `graphrt.yaml` sets this closing model (`provider/name`) for every AI step: that line wins over the files.
    pub config_model: Option<String>,
    /// The main workflow file in the folder still names a listed model: until it changes, the next change in the
    /// folder brings it back (the app may not write it, or could not).
    pub main_file_closing: bool,
}

/// A helper agent this agent asks that uses listed models: it is switched on its own page.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HelperClosing {
    pub agent_id: String,
    pub name: String,
    pub models: Vec<ClosingModel>,
}

/// What the agent note shows: the listed models of the agent, the settings the switch would change with them,
/// the workflows of an imported project and the helper agents that name listed models too.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentClosingModels {
    pub models: Vec<ClosingModel>,
    /// What the one-click switch changes besides the names (settings the new models refuse), what a backup model
    /// refuses of its step's settings, and the steps it leaves on their model.
    pub setting_changes: Vec<FitChange>,
    pub project_workflows: Vec<ProjectWorkflowClosing>,
    /// For an imported project: which of its files the person has to change.
    pub project: Option<ProjectFiles>,
    pub helpers: Vec<HelperClosing>,
    /// The switch would move at least one model (every listed step may stay on its model).
    pub can_switch: bool,
}

/// The models of the agent (its current version, or `version`) that their vendor shut down or will shut down
/// soon, with the steps that name them, the date, the replacement, both prices and what the switch changes.
#[crate::host::command]
pub fn list_closing_models(
    state: State<'_, AppState>,
    agent_id: String,
    version: Option<i64>,
) -> AppResult<AgentClosingModels> {
    closing_models_of(&state.db, &agent_id, version, crate::model_lifecycle::today())
}

/// [`list_closing_models`] on `today`.
///
/// # Errors
/// `NotFound` for an unknown agent or version; `Workflow` when a document cannot be read.
pub(crate) fn closing_models_of(
    db: &crate::storage::Database,
    agent_id: &str,
    version: Option<i64>,
    today: chrono::NaiveDate,
) -> AppResult<AgentClosingModels> {
    let agent = db.get_agent(agent_id)?;
    let version = version.unwrap_or(agent.current_version);
    let flow_yaml = if version == agent.current_version {
        agent.flow_yaml.clone()
    } else {
        crate::engine::flow_for_version(db, &agent, version)?
    };
    let models = closing_models::closing_models(&flow_yaml, today)?;
    let replaced = closing_models::replace_closing_models(&flow_yaml, today)?;
    let can_switch = replaced.as_ref().is_some_and(|replaced| !replaced.moves.is_empty());
    let setting_changes = replaced.map(|replaced| replaced.changes).unwrap_or_default();
    let mut project_workflows = Vec::new();
    if let Some(project) = crate::projects::run_for_version(db, agent_id, version)? {
        for (workflow, linked_yaml) in project.linked {
            let found = closing_models::closing_models(&linked_yaml, today).unwrap_or_default();
            if !found.is_empty() {
                project_workflows.push(ProjectWorkflowClosing { workflow, models: found });
            }
        }
    }
    let project =
        (!models.is_empty() || !project_workflows.is_empty()).then(|| project_files(db, agent_id, today)).flatten();
    let mut helpers = Vec::new();
    for helper_id in crate::agent_graph::abilities::listed_helpers(&flow_yaml).unwrap_or_default() {
        let Ok(helper) = db.get_agent(&helper_id) else { continue };
        let found = closing_models::closing_models(&helper.flow_yaml, today).unwrap_or_default();
        if !found.is_empty() {
            helpers.push(HelperClosing { agent_id: helper.id, name: helper.name, models: found });
        }
    }
    Ok(AgentClosingModels { models, setting_changes, project_workflows, project, helpers, can_switch })
}

/// The files of the agent's imported project (`None` for any other agent, or one the app made).
fn project_files(db: &crate::storage::Database, agent_id: &str, today: chrono::NaiveDate) -> Option<ProjectFiles> {
    let record = crate::projects::store::load(db, agent_id).ok().flatten().filter(|record| !record.built)?;
    let config_model = crate::projects::config::find(&record.folder)
        .ok()
        .flatten()
        .and_then(|config| config.model)
        .map(|(provider, name)| (provider.registry_name(), name))
        .filter(|(provider, name)| crate::model_lifecycle::closing(provider, name, today).is_some())
        .map(|(provider, name)| format!("{provider}/{name}"));
    let main_file_closing = std::fs::read_to_string(record.folder.join(&record.main))
        .ok()
        .and_then(|text| closing_models::closing_models(&text, today).ok())
        .is_some_and(|found| !found.is_empty());
    Some(ProjectFiles {
        writes_folder: crate::projects::write_back::allowed(db, agent_id),
        main_file: record.main,
        main_file_closing: main_file_closing || config_model.is_some(),
        config_model,
    })
}

/// Moves every model of the agent that its vendor shut down or will shut down soon to its replacement, in every
/// step and every place a step names one (backups, memory, summaries), as one new version of the agent (the old
/// one stays in the version history and can be restored). Only when the person asks: the new model may cost more.
#[crate::host::command]
pub fn replace_closing_models(state: State<'_, AppState>, agent_id: String) -> AppResult<Agent> {
    replace_closing_models_on(&state.db, &agent_id, crate::model_lifecycle::today())
}

/// [`replace_closing_models`] on `today`.
///
/// # Errors
/// `InvalidInput` when the agent names no such model; `Workflow` when the result is not a valid agent.
pub(crate) fn replace_closing_models_on(
    db: &crate::storage::Database,
    agent_id: &str,
    today: chrono::NaiveDate,
) -> AppResult<Agent> {
    // A chat change running now would save its document over this one when it ends.
    if crate::agent_builder::edit_lock::is_builder_editing(agent_id) {
        return Err(AppError::BuilderBusy);
    }
    // An edit in the project folder the app has not read yet becomes a version first, as before a chat change, so the
    // switch starts from it and writing the folder afterwards does not meet a changed folder.
    let agent = crate::projects::fresh(db, db.get_agent(agent_id)?);
    let Some(replaced) = closing_models::replace_closing_models(&agent.flow_yaml, today)? else {
        return Err(AppError::InvalidInput("this agent uses no model that is closing".into()));
    };
    if replaced.moves.is_empty() {
        // Every listed step stays on its model (its prompt ends with an Assistant message): the note says why.
        return Err(AppError::InvalidInput("no step could be switched: change the steps the list names first".into()));
    }
    crate::flow::compile_flow(&replaced.flow_yaml)?;
    let summary = format!("Moved off closing models: {}", replaced.moves.join(", "));
    let saved = db.update_agent_flow_from_version(agent_id, agent.current_version, &replaced.flow_yaml, &summary)?;
    // The project folder follows, as after Restore, when the person lets the app write it (or the builder made it).
    // A folder that could not be written still names the old model: the note says so (`main_file_closing`).
    crate::projects::sync_saved(db, &saved);
    Ok(saved)
}
