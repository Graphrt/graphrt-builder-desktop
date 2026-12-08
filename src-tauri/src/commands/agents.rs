use crate::host::State;

use crate::agent_builder;
use crate::error::AppResult;
use crate::state::AppState;
use crate::storage::models::{Agent, AgentStatus, AgentVersion, RunFilter, RunStatus};

#[crate::host::command]
pub fn list_agents(state: State<'_, AppState>) -> AppResult<Vec<Agent>> {
    state.db.list_agents()
}

#[crate::host::command]
pub fn get_agent(state: State<'_, AppState>, agent_id: String) -> AppResult<Agent> {
    state.db.get_agent(&agent_id)
}

/// "Start from scratch": a task agent with only a start and an end step, made without a
/// model. `name` is optional; the person can rename the agent in the builder.
#[crate::host::command]
pub fn create_blank_agent(state: State<'_, AppState>, name: Option<String>) -> AppResult<Agent> {
    crate::blank_agent::create_blank_agent(&state.db, name.as_deref())
}

#[crate::host::command]
pub fn rename_agent(state: State<'_, AppState>, agent_id: String, name: String) -> AppResult<Agent> {
    state.db.rename_agent(&agent_id, &name)
}

#[crate::host::command]
pub fn set_agent_status(state: State<'_, AppState>, agent_id: String, status: AgentStatus) -> AppResult<Agent> {
    state.db.set_agent_status(&agent_id, status)
}

#[crate::host::command]
pub fn delete_agent(state: State<'_, AppState>, agent_id: String) -> AppResult<()> {
    // Stop the agent's running or paused runs first, so no run task keeps writing
    // events for an agent that no longer exists. Versions, runs, schedules and
    // chain steps go with the agent (ON DELETE CASCADE).
    for status in [RunStatus::Running, RunStatus::Paused] {
        let filter = RunFilter { agent_id: Some(agent_id.clone()), status: Some(status), limit: Some(1000) };
        for run in state.db.list_runs(&filter)? {
            if let Err(error) = state.runs.abort_run(&run.id) {
                log::warn!("could not stop run {} before deleting its agent: {error}", run.id);
            }
        }
    }
    state.db.delete_agent(&agent_id)?;
    // The files it kept go with it. A failure leaves files nobody can reach, not a broken app.
    if let Err(error) = state.agent_files.forget_agent(&agent_id) {
        log::warn!("could not remove the files of deleted agent {agent_id}: {error}");
    }
    // And the project folder the builder made for it.
    if let Err(error) = crate::projects::built::forget(&state.data_dir, &agent_id) {
        log::warn!("could not remove the project folder of deleted agent {agent_id}: {error}");
    }
    // And the example of the result it was built from.
    if let Err(error) = crate::agent_builder::example_pairs::store::forget(&state.data_dir, &agent_id) {
        log::warn!("could not remove the example of deleted agent {agent_id}: {error}");
    }
    // So does what it remembered about people.
    if let Err(error) = state.memory.forget_agent(&agent_id) {
        log::warn!("could not remove the memory of deleted agent {agent_id}: {error}");
    }
    // And the agent files that went online with it.
    state.deploy.forget_shipped_files(&agent_id);
    // Agents that asked it for help stop listing it, so their runs keep working.
    let registry = crate::flow::draft_node_registry();
    let runnable_kinds = crate::agent_graph::registry_kinds(&crate::flow::node_registry());
    let mut context = crate::agent_graph::GraphContext::new(&registry);
    context.validation.runnable_kinds = Some(&runnable_kinds);
    crate::agent_graph::abilities::remove_helper_everywhere(&state.db, &agent_id, &context);
    Ok(())
}

#[crate::host::command]
pub fn list_agent_versions(state: State<'_, AppState>, agent_id: String) -> AppResult<Vec<AgentVersion>> {
    state.db.list_agent_versions(&agent_id)
}

#[crate::host::command]
pub fn restore_agent_version(state: State<'_, AppState>, agent_id: String, version: i64) -> AppResult<Agent> {
    let agent_before = state.db.get_agent(&agent_id)?;
    let restored_agent = state.db.restore_agent_version(&agent_id, version)?;
    // The project folder follows the restored version now (Undo and Redo included).
    crate::projects::sync_saved(&state.db, &restored_agent);
    agent_builder::history::record_restore(&state.db, &agent_before, &restored_agent, version);
    Ok(restored_agent)
}
