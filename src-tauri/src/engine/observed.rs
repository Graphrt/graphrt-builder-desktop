//! Runs of an agent's flow that are followed and thrown away: the replays a healing proves a
//! fix with and the cheaper-model test of the savings advice. Nothing is stored and nothing
//! changes for the agent.

use graphrt_core::RunInput;

use super::chosen_files::{put_file_inputs_in_workspace, InputCopies};
use super::{preparation, RunManager};
use crate::error::{AppError, AppResult};
use crate::recordings::instrument::RecordingPlan;
use crate::recordings::observe::{follow, Observation};
use crate::storage::models::Agent;
use crate::storage::Database;

impl RunManager {
    /// Runs `flow_yaml` as the agent would, with `inputs`, under the recording of `plan`, and
    /// reports how it went. The calls the recording did not have are in `misses`. With
    /// `files_chosen` (see [`files_were_chosen`]) the paths of `file` / `file-list` inputs become
    /// files again, as for the run the user started.
    ///
    /// # Errors
    /// Whatever starting a run reports (a flow that does not compile, a missing key or plugin), and
    /// `InvalidInput` when a chosen file is not there any more.
    pub(crate) async fn observe_flow(
        &self,
        agent: &Agent,
        flow_yaml: &str,
        inputs: serde_json::Value,
        files_chosen: bool,
        plan: &RecordingPlan,
    ) -> AppResult<Observation> {
        let tools = self.agent_tools(&agent.id);
        let trusted_hosts = self.db.trusted_lookup_hosts(&agent.id)?;
        // The test of a cheaper model writes nothing in the agent's folder.
        let folders = match plan.trial {
            Some(_) => self.run_folders_read_only(&agent.id, flow_yaml)?,
            None => self.run_folders(&agent.id, flow_yaml, None)?,
        };
        // The test plays a run that had the deck maps at their paths in the agent's folder (the
        // files stay as they are) and, for a run the person watched, a visible browser window: the
        // same step input, so the recording has it.
        let test_flow = match (&plan.trial, &folders.agent_folder) {
            (Some(_), Some(_)) => crate::deck_map::with_run_paths(flow_yaml),
            _ => flow_yaml.to_owned(),
        };
        let test_flow = match plan.trial.is_some() && recorded_watched(plan) {
            true => crate::browser_recorder::watch::watch_copy(&test_flow)?,
            false => test_flow,
        };
        let flow_yaml = test_flow.as_str();
        // An agent on Graphrt Credit with a money limit needs the price of the tried model, as any run.
        if plan.trial.is_some() {
            self.remember_router_prices(flow_yaml).await;
        }
        let engine = self.engine_for(agent, flow_yaml, &trusted_hosts, tools, None, &folders.plugin_env, Some(plan))?;
        // A test plays the run for whom it was made: the owner for a run started in the app, nobody
        // in particular for a schedule or a chain (as `start_run_with` does).
        let mut run_input = RunInput::new();
        if plan.as_person {
            run_input = run_input
                .sys("user_id", crate::memory::APP_USER)
                .sys(graphrt_core::memory::USER_SOURCE_VAR, crate::memory::USER_SOURCE);
        }
        if let Some(folder) = &folders.agent_folder {
            run_input = run_input
                .sys(super::PROJECT_WORKFLOW_DIR, folder.to_string_lossy().as_ref())
                .sys(super::PROJECT_RUN_DIR, folder.to_string_lossy().as_ref());
        }
        run_input.inputs = preparation::json_object_to_value_map(inputs, "run inputs")?;
        if files_chosen {
            super::chosen_files::attach_chosen_files(flow_yaml, &mut run_input.inputs)?;
            if let Some(access) = self.file_access(&agent.id) {
                // A test reuses the copy the recorded run stored instead of storing one more.
                let recording = match plan.trial {
                    Some(_) => Some(std::fs::read_to_string(plan.session.path()).map_err(|error| {
                        AppError::Internal(format!("could not read the recording of the test: {error}"))
                    })?),
                    None => None,
                };
                let copies = match &recording {
                    Some(recording) => InputCopies::Reuse { recording },
                    None => InputCopies::Store,
                };
                put_file_inputs_in_workspace(&access, flow_yaml, &mut run_input.inputs, copies).await?;
            }
        }
        run_input.env = preparation::workflow_env(flow_yaml, &self.credentials)?;
        let stream = engine.run(run_input);
        // The guard of a test aborts the run where it stops (see `recordings::trial`).
        if let Some(guard) = &plan.trial {
            guard.attach(stream.handle());
        }
        let mut observation = follow(stream).await;
        let summary = plan.session.finish();
        observation.misses = summary.misses;
        // A step that swallowed the missing call (an agent hands a failed tool call to its
        // model) still leaves the run unproven.
        if !observation.misses.is_empty() {
            observation.succeeded = false;
        }
        Ok(observation)
    }
}

/// Whether the recording of `plan` is of a run the person watched: a recorded
/// `browser-automation.open` step has both `headed` and `highlight` on, as
/// `browser_recorder::watch` sets them (an agent's own step may be `headed` alone).
pub(super) fn recorded_watched(plan: &RecordingPlan) -> bool {
    let Ok(recording) = graphrt_record::Recording::load(plan.session.path()) else { return false };
    recording.entries.iter().any(|entry| {
        let on = |key: &str| {
            entry.input.pointer(&format!("/config/{key}")).and_then(serde_json::Value::as_bool) == Some(true)
        };
        entry.kind == graphrt_record::Kind::Node
            && entry.target == crate::browser_recorder::watch::OPEN_KIND
            && on("headed")
            && on("highlight")
    })
}

/// Whether the stored inputs of run `run_id` hold files the user chose in the app, so that a
/// replay may turn their paths into files again: the flow has a `file` or `file-list` input and the
/// run got past its start step. Paths given by any other caller (a schedule, a chain, a plugin
/// trigger) are refused at the start step, so such a run never did, and a replay never reads them.
///
/// # Errors
/// The flow or the run's events cannot be read.
pub(crate) fn files_were_chosen(db: &Database, run_id: &str, flow_yaml: &str) -> AppResult<bool> {
    let summary = crate::flow::summarize_flow(flow_yaml)?;
    let has_file_input = summary
        .inputs
        .iter()
        .any(|input| matches!(input.input_type.to_ascii_lowercase().as_str(), "file" | "file-list" | "array[file]"));
    if !has_file_input {
        return Ok(false);
    }
    let workflow = graphrt_core::Workflow::parse(flow_yaml).map_err(|error| AppError::Workflow(error.to_string()))?;
    let starts: Vec<&str> =
        workflow.graph.nodes.iter().filter(|node| node.kind == "start").map(|node| node.id.as_str()).collect();
    Ok(db.list_run_events(run_id)?.iter().any(|record| {
        record.event["type"] == "node_succeeded"
            && record.event["node_id"].as_str().is_some_and(|node| starts.contains(&node))
    }))
}
