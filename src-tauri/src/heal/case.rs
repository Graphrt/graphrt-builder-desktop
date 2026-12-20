//! The recorded runs a proposal is proved against, and the failure of a stored run.

use graphrt_heal::{Failure, Role};
use serde_json::Value;

use crate::error::{AppError, AppResult};
use crate::recordings::RecordingStore;
use crate::storage::models::{Run, RunFilter, RunStatus};
use crate::storage::Database;

/// Runs looked at for good recordings, newest first.
const RECORDED_RUNS_SEARCHED: i64 = 40;

/// Up to `max` runs of `agent_id` that succeeded and have a recording of their own (not a replay), newest first, as
/// cases of `role`; `except` (a failed run being mended) is left out.
///
/// # Errors
/// Storage errors.
pub fn recorded_good_cases(
    db: &Database,
    store: &RecordingStore,
    agent_id: &str,
    except: Option<&str>,
    role: Role,
    max: usize,
) -> AppResult<Vec<Case>> {
    let runs = db.list_runs(&RunFilter {
        agent_id: Some(agent_id.to_owned()),
        status: None,
        limit: Some(RECORDED_RUNS_SEARCHED),
    })?;
    let agent = db.get_agent(agent_id)?;
    let mut cases = Vec::new();
    for run in runs {
        let usable = run.status == RunStatus::Succeeded
            && Some(run.id.as_str()) != except
            && store.has(&run.id)
            && store.replay_of(&run.id).is_none();
        if usable {
            let inputs = db.get_run_inputs(&run.id)?.unwrap_or_else(|| serde_json::json!({}));
            let flow_yaml = crate::engine::flow_for_version(db, &agent, run.agent_version)?;
            let files_chosen = crate::engine::files_were_chosen(db, &run.id, &flow_yaml)?;
            cases.push(Case { run_id: run.id, inputs, files_chosen, role });
        }
        if cases.len() >= max {
            break;
        }
    }
    Ok(cases)
}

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
