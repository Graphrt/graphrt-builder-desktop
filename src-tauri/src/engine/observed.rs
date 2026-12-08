//! Runs of an agent's flow that are followed and thrown away: the replays a healing proves a
//! fix with and the cheaper-model test of the savings advice. Nothing is stored and nothing
//! changes for the agent.

use graphrt_core::RunInput;

use super::{preparation, RunManager};
use crate::error::AppResult;
use crate::recordings::instrument::RecordingPlan;
use crate::recordings::observe::{follow, Observation};
use crate::storage::models::Agent;

impl RunManager {
    /// Runs `flow_yaml` as the agent would, with `inputs`, under the recording of `plan`, and
    /// reports how it went. The calls the recording did not have are in `misses`.
    ///
    /// # Errors
    /// Whatever starting a run reports (a flow that does not compile, a missing key or plugin).
    pub(crate) async fn observe_flow(
        &self,
        agent: &Agent,
        flow_yaml: &str,
        inputs: serde_json::Value,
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
