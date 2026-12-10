//! Runs of an agent's flow that are followed and thrown away: the replays a healing proves a
//! fix with and the cheaper-model test of the savings advice. Nothing is stored and nothing
//! changes for the agent.

use graphrt_core::RunInput;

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
        let folders = self.run_folders(&agent.id, flow_yaml, None)?;
        let engine = self.engine_for(agent, flow_yaml, &trusted_hosts, tools, None, &folders.plugin_env, Some(plan))?;
        let mut run_input = RunInput::new()
            .sys("user_id", crate::memory::APP_USER)
            .sys(graphrt_core::memory::USER_SOURCE_VAR, crate::memory::USER_SOURCE);
        if let Some(folder) = &folders.agent_folder {
            run_input = run_input
                .sys(super::PROJECT_WORKFLOW_DIR, folder.to_string_lossy().as_ref())
                .sys(super::PROJECT_RUN_DIR, folder.to_string_lossy().as_ref());
        }
        run_input.inputs = preparation::json_object_to_value_map(inputs, "run inputs")?;
        if files_chosen {
            super::chosen_files::attach_chosen_files(flow_yaml, &mut run_input.inputs)?;
            if let Some(access) = self.file_access(&agent.id) {
                super::chosen_files::copy_file_inputs_to_workspace(&access, flow_yaml, &mut run_input.inputs).await?;
            }
        }
        run_input.env = preparation::workflow_env(flow_yaml, &self.credentials)?;
        let mut observation = follow(engine.run(run_input)).await;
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
