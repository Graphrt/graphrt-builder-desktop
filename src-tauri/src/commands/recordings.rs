//! Recordings of runs on the run result screen: see [`crate::recordings`].

use crate::host::State;

use crate::error::{AppError, AppResult};
use crate::recordings::compare::{compare_runs, RecordingComparison};
use crate::recordings::{RecordedRun, RecordingRequest, RunRecording};
use crate::state::AppState;
use crate::storage::models::{Run, RunTrigger};

/// What the run's recording holds (`saved: false` when it has none).
#[crate::host::command]
pub fn get_run_recording(state: State<'_, AppState>, run_id: String) -> AppResult<RunRecording> {
    state.recordings.describe(&run_id)
}

/// Runs of the agent that have a recording, newest first.
#[crate::host::command]
pub fn list_recorded_runs(state: State<'_, AppState>, agent_id: String) -> AppResult<Vec<RecordedRun>> {
    crate::recordings::recorded_runs(&state.db, &state.recordings, &agent_id)
}

/// Plays a recorded run again: a new run served from the recording, with no model call.
#[crate::host::command]
pub async fn replay_run(state: State<'_, AppState>, run_id: String) -> AppResult<Run> {
    let source = state.db.get_run(&run_id)?;
    let inputs = state.db.get_run_inputs(&run_id)?.unwrap_or_else(|| serde_json::json!({}));
    state
        .runs
        .start_run_recorded(
            &source.agent_id,
            RunTrigger::Manual,
            inputs,
            RecordingRequest::Replay { source_run_id: run_id },
        )
        .await
}

/// Runs the agent again with the same inputs and keeps a recording of that run.
#[crate::host::command]
pub async fn run_again_recorded(state: State<'_, AppState>, run_id: String) -> AppResult<Run> {
    let source = state.db.get_run(&run_id)?;
    let inputs = state.db.get_run_inputs(&run_id)?.ok_or_else(|| {
        AppError::InvalidInput("the inputs of this run were not kept, so it cannot be run again the same way".into())
    })?;
    state.runs.start_run_recorded(&source.agent_id, RunTrigger::Manual, inputs, RecordingRequest::Record).await
}

/// How two recordings differ, step by step.
#[crate::host::command]
pub fn compare_run_recordings(
    state: State<'_, AppState>,
    first_run_id: String,
    second_run_id: String,
) -> AppResult<RecordingComparison> {
    compare_runs(&state.recordings, &first_run_id, &second_run_id)
}

/// Removes the recording of a run (the run itself stays).
#[crate::host::command]
pub fn delete_run_recording(state: State<'_, AppState>, run_id: String) -> AppResult<()> {
    state.recordings.delete(&run_id)
}
