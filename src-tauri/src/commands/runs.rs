use crate::host::State;

use crate::error::AppResult;
use crate::state::AppState;
use crate::storage::models::{Run, RunEventRecord, RunFilter, RunTrigger};

#[crate::host::command]
pub async fn start_run(
    state: State<'_, AppState>,
    agent_id: String,
    trigger: RunTrigger,
    inputs: serde_json::Value,
    watch: Option<bool>,
) -> AppResult<Run> {
    if watch == Some(true) {
        state.browser_recorder.require_current_plugin()?;
        return state.runs.start_run_watched(&agent_id, trigger, inputs).await;
    }
    state.runs.start_run_with_chosen_files(&agent_id, trigger, inputs).await
}

#[crate::host::command]
pub async fn resume_run(state: State<'_, AppState>, run_id: String, node_inputs: serde_json::Value) -> AppResult<Run> {
    state.runs.resume_run(&run_id, node_inputs).await
}

#[crate::host::command]
pub fn abort_run(state: State<'_, AppState>, run_id: String) -> AppResult<()> {
    state.runs.abort_run(&run_id)
}

#[crate::host::command]
pub fn list_runs(state: State<'_, AppState>, filter: Option<RunFilter>) -> AppResult<Vec<Run>> {
    state.db.list_runs(&filter.unwrap_or_default())
}

#[crate::host::command]
pub fn get_run(state: State<'_, AppState>, run_id: String) -> AppResult<Run> {
    state.db.get_run(&run_id)
}

#[crate::host::command]
pub fn list_run_events(state: State<'_, AppState>, run_id: String) -> AppResult<Vec<RunEventRecord>> {
    state.db.list_run_events(&run_id)
}
