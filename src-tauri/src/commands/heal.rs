//! Mending a failed run: see [`crate::heal`].

use crate::host::State;

use graphrt_heal::{Budget, Role};

use crate::error::{AppError, AppResult};
use crate::heal::case::{failure_of_run, Case};
use crate::heal::{self, FailedStep, HealReport, Healing, Mended, ProvedAgainst};
use crate::state::AppState;
use crate::storage::models::{Agent, RunFilter, RunStatus};

/// Earlier runs looked at for good recordings.
const EARLIER_SEARCHED: i64 = 40;

fn earlier_cases(state: &AppState, agent_id: &str, failed_run_id: &str) -> AppResult<Vec<Case>> {
    let runs = state.db.list_runs(&RunFilter {
        agent_id: Some(agent_id.to_owned()),
        status: None,
        limit: Some(EARLIER_SEARCHED),
    })?;
    let mut cases = Vec::new();
    for run in runs {
        let usable = run.status == RunStatus::Succeeded
            && run.id != failed_run_id
            && state.recordings.has(&run.id)
            && state.recordings.replay_of(&run.id).is_none();
        if usable {
            let inputs = state.db.get_run_inputs(&run.id)?.unwrap_or_else(|| serde_json::json!({}));
            let flow_yaml =
                crate::engine::flow_for_version(&state.db, &state.db.get_agent(agent_id)?, run.agent_version)?;
            let files_chosen = crate::engine::files_were_chosen(&state.db, &run.id, &flow_yaml)?;
            cases.push(Case { run_id: run.id, inputs, files_chosen, role: Role::Previous });
        }
        if cases.len() >= heal::MAX_EARLIER_RUNS {
            break;
        }
    }
    Ok(cases)
}

/// Looks for a fix of a failed run and proves it against the recordings. It needs the run's
/// recording. A proposal is only shown, never saved, until the person approves it.
#[crate::host::command]
pub async fn propose_run_fix(state: State<'_, AppState>, run_id: String) -> AppResult<HealReport> {
    let run = state.db.get_run(&run_id)?;
    let agent = state.db.get_agent(&run.agent_id)?;
    if !state.recordings.has(&run_id) {
        return Err(AppError::NotFound(format!("a recording of run {run_id}")));
    }
    let failure = failure_of_run(&state.db, &run)?;
    let flow_yaml = crate::engine::flow_for_version(&state.db, &agent, run.agent_version)?;
    let inputs = state.db.get_run_inputs(&run_id)?.unwrap_or_else(|| serde_json::json!({}));
    let healing = Healing {
        runs: &state.runs,
        store: &state.recordings,
        agent: &agent,
        flow_yaml: &flow_yaml,
        failed: Case {
            run_id: run_id.clone(),
            inputs,
            files_chosen: crate::engine::files_were_chosen(&state.db, &run_id, &flow_yaml)?,
            role: Role::Failed,
        },
        earlier: earlier_cases(&state, &agent.id, &run_id)?,
        secrets: state.runs.recording_secrets_for(&flow_yaml),
        failure_from_events: failure,
    };
    let proposer = heal::proposer_for(&state.runs, &state.db, &state.credentials)?;
    let mended = heal::mend(healing, proposer.as_ref(), Budget::default()).await?;
    Ok(match mended {
        Mended::Report(report) => report,
        Mended::Healed { failed, healed } => {
            let summary = format!("Fixed {}: {}", failed.step, first_sentence(&healed.explanation));
            let proposal_id = state.heal.keep(&agent.id, run.agent_version, healed.workflow.clone(), summary);
            HealReport::Proposal {
                proposal_id,
                failed: FailedStep { step: failed.step, message: failed.message },
                cause: healed.cause.as_str().to_owned(),
                explanation: healed.explanation.clone(),
                diff: healed.diff.clone(),
                steps: healed.changes.nodes.clone(),
                proved_against: healed
                    .evidence
                    .iter()
                    .map(|case| ProvedAgainst {
                        run_id: case.case.clone(),
                        is_the_failed_run: case.role == Role::Failed,
                    })
                    .collect(),
            }
        }
    })
}

fn first_sentence(text: &str) -> String {
    const MAX_CHARS: usize = 120;
    let line = text.lines().next().unwrap_or(text).trim();
    line.chars().take(MAX_CHARS).collect()
}

/// Approves a proposed fix: the agent gets it as its next version.
#[crate::host::command]
pub fn apply_run_fix(state: State<'_, AppState>, proposal_id: String) -> AppResult<Agent> {
    state.heal.approve(&state.db, &proposal_id)
}

/// Refuses a proposed fix: nothing changes.
#[crate::host::command]
pub fn reject_run_fix(state: State<'_, AppState>, proposal_id: String) -> AppResult<()> {
    state.heal.refuse(&proposal_id)
}
