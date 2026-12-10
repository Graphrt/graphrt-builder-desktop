//! The recorded runs a proposal is proved against, and the failure of a stored run.

use graphrt_heal::{Failure, Role};
use serde_json::Value;

use crate::error::{AppError, AppResult};
use crate::storage::models::{Run, RunStatus};
use crate::storage::Database;

/// A recorded run to replay with the edited agent.
#[derive(Debug, Clone)]
pub struct Case {
    pub run_id: String,
    pub inputs: Value,
    /// The paths of its file inputs are files the user chose (see `engine::files_were_chosen`).
    pub files_chosen: bool,
    pub role: Role,
}

/// The first step of the run that failed and was not handled, from its stored events.
///
/// # Errors
/// `InvalidInput` for a run that did not fail.
pub fn failure_of_run(db: &Database, run: &Run) -> AppResult<Option<Failure>> {
    if run.status != RunStatus::Failed {
        return Err(AppError::InvalidInput("only a run that failed can be mended".into()));
    }
    let events = db.list_run_events(&run.id)?;
    Ok(events.iter().find_map(|record| {
        let event = &record.event;
        let is_unhandled_failure = event["type"] == "node_failed" && event["handled"] != Value::Bool(true);
        is_unhandled_failure.then(|| Failure {
            node_id: event["node_id"].as_str().unwrap_or_default().to_owned(),
            node_type: String::new(),
            kind: event["error_type"].as_str().unwrap_or_default().to_owned(),
            message: event["error"].as_str().unwrap_or_default().to_owned(),
        })
    }))
}
