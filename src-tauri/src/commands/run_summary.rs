//! Run summaries for the Run result (07) and Home (09) screens; see [`crate::run_summary`].

use crate::host::State;

use crate::error::AppResult;
use crate::run_provenance::{self, RunProvenance};
use crate::run_summary::{self, AgentRunStats, PartialRun, RunSummary};
use crate::state::AppState;

/// Headline, items, counters, step and approval counts of one run.
#[crate::host::command]
pub fn get_run_summary(state: State<'_, AppState>, run_id: String) -> AppResult<RunSummary> {
    let mut summary = run_summary::get_run_summary(&state.db, &run_id)?;
    // A replay gave back the recorded answers and called no AI model.
    if state.recordings.replay_of(&run_id).is_some() {
        summary.budget = summary.budget.map(crate::run_budget::RunBudget::for_a_replay);
    }
    Ok(summary)
}

/// Where the figures of a run's answer `text` come from (the facts a workflow collected and the
/// figures nobody could source); `None` for a run without them.
#[crate::host::command]
pub fn get_run_provenance(
    state: State<'_, AppState>,
    run_id: String,
    text: String,
) -> AppResult<Option<RunProvenance>> {
    run_provenance::get_run_provenance(&state.db, &run_id, &text)
}

/// Last-7-days run stats of one agent, or of every agent when `agentId` is omitted.
#[crate::host::command]
pub fn list_agent_run_stats(state: State<'_, AppState>, agent_id: Option<String>) -> AppResult<Vec<AgentRunStats>> {
    run_summary::agent_run_stats(&state.db, agent_id.as_deref())
}

/// Which of the runs succeeded with items that failed, and what failed (the yellow mark of Home and the run history).
#[crate::host::command]
pub fn list_partial_runs(state: State<'_, AppState>, run_ids: Vec<String>) -> AppResult<Vec<PartialRun>> {
    run_summary::list_partial_runs(&state.db, &run_ids)
}

/// Opens the target of a card's `Action.OpenUrl` in the default browser, after the person
/// clicked it. Only `https` and `mailto` links (see [`crate::ui_blocks::is_openable_link`]).
///
/// @throws AppError::InvalidInput - when the link is not https or mailto
/// @throws AppError::Internal - when the browser cannot be started
#[crate::host::command]
pub fn open_card_link(url: String) -> AppResult<()> {
    if !crate::ui_blocks::is_openable_link(&url) {
        return Err(crate::error::AppError::InvalidInput("cards can only open https and mailto links".into()));
    }
    crate::crash_reports::sharing::open_in_browser(&url)
}

/// Opens a file the run made with its default app, after the person clicked "Open file".
/// Only a file the run's steps reported and wrote (see [`crate::run_files`]).
#[crate::host::command]
pub fn open_run_file(state: State<'_, AppState>, run_id: String, path: String) -> AppResult<()> {
    crate::run_files::open_run_file(&state.db, &run_id, &path)
}

/// Opens the folder of a file the run made in the file manager.
#[crate::host::command]
pub fn open_run_file_folder(state: State<'_, AppState>, run_id: String, path: String) -> AppResult<()> {
    crate::run_files::open_run_file_folder(&state.db, &run_id, &path)
}
