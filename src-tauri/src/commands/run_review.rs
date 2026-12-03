//! Reviewing paused runs (screen 19) and the inputs runs started with (screens 06, 07);
//! see [`crate::run_review`] and `storage::run_inputs`.

use crate::host::State;

use crate::error::AppResult;
use crate::run_review::{self, RunReview};
use crate::state::AppState;

/// What the run waits for. Without `runId`: the latest run waiting on human input (`null` when none).
#[crate::host::command]
pub fn get_run_review(state: State<'_, AppState>, run_id: Option<String>) -> AppResult<Option<RunReview>> {
    match run_id {
        Some(run_id) => run_review::get_run_review(&state.db, &run_id).map(Some),
        None => run_review::latest_pending_review(&state.db),
    }
}

/// The inputs the run started with (`null` for runs from before inputs were kept).
#[crate::host::command]
pub fn get_run_inputs(state: State<'_, AppState>, run_id: String) -> AppResult<Option<serde_json::Value>> {
    state.db.get_run_inputs(&run_id)
}

/// Inputs of the agent's latest run, to prefill the next one (`null` when it never ran).
/// An input whose default the agent changed since that run is left out, so the form shows
/// the new default (see [`crate::run_prefill`]).
#[crate::host::command]
pub fn get_last_run_inputs(state: State<'_, AppState>, agent_id: String) -> AppResult<Option<serde_json::Value>> {
    crate::run_prefill::last_run_inputs_for_form(&state.db, &agent_id)
}
