//! What a run costs and where a cheaper model will do: see [`crate::cost`].

use crate::host::State;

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
