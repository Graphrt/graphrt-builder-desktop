//! The `agents` graphrt tool provider: every stored agent is a tool.
//!
//! graphrt has no sub-workflow node, so the host provides "agent calls agent"
//! through graphrt's tool contract ([`ToolRuntime`]). A `tool` node with
//! `provider_id: agents, tool_name: <agent id>` (or an `agent` node listing
//! `agents/<id>` in its `tools`) runs that agent's CURRENT version to completion
//! as a nested graphrt run and gets its run outputs back (`text` and `json`).
//!
//! Nested runs are not recorded as top-level runs: the caller's run already
//! records the call (its `tool` node outputs, or the `agent` node's
//! `tool_call` / `tool_result` events), the Runs screen stays a list of things
//! the user started, and the run driver does not have to know about nesting.
//! Dropping the caller (abort, node timeout) drops the nested run with it,
//! because graphrt runs are polled by their stream and never spawned.
//!
//! Guards:
//! - Recursion: each runtime carries the chain of agents above it. Calling an
//!   agent already in that chain (itself, or a cycle A → B → A) fails, and so
//!   does going deeper than [`MAX_AGENT_CALL_DEPTH`] nested calls.
//! - Time: a nested run gets at most [`NESTED_RUN_TIMEOUT`].
//! - Approval: a nested run that pauses (human input / tool approval) is
//!   stopped and the call fails with [`APPROVAL_NOT_SUPPORTED_MESSAGE`]; the
//!   paused state would have nowhere to be resumed from.
//! - A paused agent (status `paused`, e.g. a paused team member) refuses calls.
//! - Budget: the top-level agent's "agent calls per run" guardrail
//!   (`teams::guardrails`) caps the calls of one run segment, nested calls
//!   included; calls beyond it get an error result instead of running.

#[cfg(test)]
mod tests;

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Duration;

use futures::future::BoxFuture;
use futures::StreamExt;
use graphrt_core::tool::{ToolCallContext, ToolError, ToolOutput, ToolRegistry, ToolRuntime, ToolSpec};
use graphrt_core::{Event, IndexMap, RunInput, RunStream, Value};

use super::{preparation, ModelRegistrySource};
use crate::agent_steps::{self, AGENT_TOOL_PROVIDER, APPROVAL_NOT_SUPPORTED_MESSAGE};
use crate::credentials::CredentialStore;
use crate::error::AppResult;
use crate::storage::models::{Agent, AgentStatus};
use crate::storage::Database;

/// Most nested agent calls below a top-level run (A → B → C → D is depth 3).
pub const MAX_AGENT_CALL_DEPTH: usize = 3;
/// Longest a nested agent run may take.
pub const NESTED_RUN_TIMEOUT: Duration = Duration::from_secs(10 * 60);

/// What building an engine needs; shared by top-level and nested runs.
#[derive(Debug, Clone)]
pub(crate) struct EngineDependencies {
    pub(crate) db: Arc<Database>,
    pub(crate) credentials: Arc<CredentialStore>,
    pub(crate) model_source: Arc<dyn ModelRegistrySource>,
    /// The agents' file workspaces; a nested agent works in its own.
    pub(crate) agent_files: Option<Arc<crate::agent_files::AgentFiles>>,
    /// Long term memory only reads (tests and release checks): no run saves a note.
    pub(crate) read_only_memory: bool,
    /// The test of a cheaper model this run is (see `recordings::trial`): its helper agents stop
    /// the test before their first step. `None` for every other run.
    pub(crate) trial: Option<crate::recordings::instrument::RecordingPlan>,
}

/// The tool registry for a run of `agent_ids_above.last()`: holds the `agents`
/// provider, which knows the agents above it so it can refuse recursion.
pub(crate) fn agent_tool_registry(dependencies: &EngineDependencies, agent_ids_above: Vec<String>) -> ToolRegistry {
    let limit = agent_ids_above
        .first()
        .and_then(|top_agent_id| crate::teams::guardrails::max_agent_calls_per_run(&dependencies.db, top_agent_id));
    registry_with_budget(dependencies, agent_ids_above, Arc::new(AgentCallBudget::new(limit)))
}

/// Agent calls left in one run segment; shared by the run and its nested runs.
#[derive(Debug)]
struct AgentCallBudget {
    limit: Option<u32>,
    used: AtomicU32,
}

impl AgentCallBudget {
    fn new(limit: Option<u32>) -> Self {
        Self { limit, used: AtomicU32::new(0) }
    }

    /// Counts one call, or returns the refusal when the limit is reached.
    fn take_one(&self) -> Result<(), String> {
        let Some(limit) = self.limit else { return Ok(()) };
        let previous = self.used.fetch_add(1, Ordering::SeqCst);
        if previous < limit {
            return Ok(());
        }
        Err(format!(
            "the limit of {limit} agent calls per run is reached, so this call did not run; finish with what you have"
        ))
    }
}

fn registry_with_budget(
    dependencies: &EngineDependencies,
    agent_ids_above: Vec<String>,
    budget: Arc<AgentCallBudget>,
) -> ToolRegistry {
    let runtime =
        AgentToolRuntime { dependencies: dependencies.clone(), agent_ids_above, timeout: NESTED_RUN_TIMEOUT, budget };
    let mut registry = ToolRegistry::new();
    registry.add(AGENT_TOOL_PROVIDER, Arc::new(runtime));
    // Installed plugins' tools (provider = plugin name), next to the `agents` provider.
    crate::plugins::add_plugin_tools(&mut registry);
    // MCP servers from Connections > Advanced (connected only when a node uses them).
    crate::mcp::add_mcp_tools(&mut registry, &dependencies.credentials);
    registry
}

/// Calls stored agents as tools. One instance per (nested) run.
#[derive(Debug)]
struct AgentToolRuntime {
    dependencies: EngineDependencies,
    /// Agents whose runs are waiting on this one, top-level first; the last is the caller.
    agent_ids_above: Vec<String>,
    timeout: Duration,
    budget: Arc<AgentCallBudget>,
}

/// Why a call cannot start; becomes an error result the caller's model can read.
fn recursion_error(agent_ids_above: &[String], agent: &Agent) -> Option<String> {
    if agent_ids_above.iter().any(|agent_id| agent_id == &agent.id) {
        return Some(format!(
            "{} is already running in this chain of agent calls; an agent cannot call itself, directly or through other agents",
            agent.name
        ));
    }
    // The top-level run is not a nested call, so the depth is the number of agents above minus one.
    if agent_ids_above.len() > MAX_AGENT_CALL_DEPTH {
        return Some(format!("agents can call other agents at most {MAX_AGENT_CALL_DEPTH} levels deep"));
    }
    None
}

impl AgentToolRuntime {
    fn list_specs(&self) -> Result<Vec<ToolSpec>, ToolError> {
        let agents = self
            .dependencies
            .db
            .list_agents()
            .map_err(|error| ToolError { tool: "*".into(), message: error.to_string() })?;
        Ok(agents
            .iter()
            .filter(|agent| !self.agent_ids_above.contains(&agent.id))
            .filter_map(|agent| {
                let signature = agent_steps::read_signature(&agent.flow_yaml).ok()?;
                let outputs =
                    if signature.outputs.is_empty() { "nothing".into() } else { signature.outputs.join(", ") };
                Some(ToolSpec {
                    name: agent.id.clone(),
                    description: format!(
                        "Runs the agent \"{}\": {} Gives back: {outputs}.",
                        agent.name,
                        agent.description.trim()
                    ),
                    parameters: agent_steps::tool_parameters_schema(&signature),
                    // A helper agent asks for its own approvals (its sending steps wait for
                    // one), so calling it is no send or payment of the calling agent.
                    effects: Vec::new(),
                })
            })
            .collect())
    }

    async fn call_agent(&self, agent_id: &str, arguments: serde_json::Value) -> Result<ToolOutput, ToolError> {
        let agent = self
            .dependencies
            .db
            .get_agent(agent_id)
            .map_err(|error| ToolError { tool: agent_id.to_owned(), message: error.to_string() })?;
        if let Some(message) = recursion_error(&self.agent_ids_above, &agent) {
            return Ok(ToolOutput::error(message));
        }
        if agent.status == AgentStatus::Paused {
            return Ok(ToolOutput::error(format!("{} is paused", agent.name)));
        }
        if let Err(message) = self.budget.take_one() {
            return Ok(ToolOutput::error(message));
        }
        let stream = match self.start_nested_run(&agent, arguments) {
            Ok(stream) => stream,
            Err(error) => return Ok(ToolOutput::error(format!("could not start {}: {error}", agent.name))),
        };
        let handle = stream.handle();
        match tokio::time::timeout(self.timeout, wait_for_outcome(stream)).await {
            Ok(outcome) => Ok(outcome.into_tool_output(&agent.name)),
            Err(_) => {
                handle.abort("took too long as a step");
                let minutes = self.timeout.as_secs() / 60;
                Ok(ToolOutput::error(format!("{} took longer than {minutes} minutes and was stopped", agent.name)))
            }
        }
    }

    fn start_nested_run(&self, agent: &Agent, arguments: serde_json::Value) -> AppResult<RunStream> {
        let mut agent_ids_below = self.agent_ids_above.clone();
        agent_ids_below.push(agent.id.clone());
        let trusted_hosts = self.dependencies.db.trusted_lookup_hosts(&agent.id)?;
        let file_access = self.dependencies.agent_files.clone().map(|files| crate::agent_files::FileAccess {
            files,
            scope: crate::agent_files::FileScope::agent(&agent.id),
        });
        let scope = preparation::RunScope {
            agent_id: Some(&agent.id),
            trusted_hosts: &trusted_hosts,
            files: file_access.as_ref(),
            plugin_env: None,
        };
        let flow_yaml = match self.dependencies.read_only_memory {
            true => crate::agent_graph::abilities::without_memory_writes(&agent.flow_yaml)?,
            false => agent.flow_yaml.clone(),
        };
        let engine = preparation::build_engine(
            &flow_yaml,
            &scope,
            &self.dependencies.credentials,
            &self.dependencies.db,
            &*self.dependencies.model_source,
            registry_with_budget(&self.dependencies, agent_ids_below, self.budget.clone()),
        )?;
        let engine = super::helpers::link_helper_agents(engine, &flow_yaml, &self.dependencies)?;
        let mut run_input = RunInput::new();
        run_input.inputs = preparation::json_object_to_value_map(arguments, "step inputs")?;
        run_input.env = preparation::workflow_env(&agent.flow_yaml, &self.dependencies.credentials)?;
        Ok(engine.run(run_input))
    }
}

impl ToolRuntime for AgentToolRuntime {
    fn list(&self) -> BoxFuture<'_, Result<Vec<ToolSpec>, ToolError>> {
        Box::pin(async move { self.list_specs() })
    }

    /// `context` is always empty here: this runtime does not accept secrets.
    fn call<'a>(
        &'a self,
        name: &'a str,
        arguments: serde_json::Value,
        _context: &'a ToolCallContext,
    ) -> BoxFuture<'a, Result<ToolOutput, ToolError>> {
        Box::pin(self.call_agent(name, arguments))
    }
}

/// How a nested run ended.
#[derive(Debug)]
enum NestedOutcome {
    Succeeded(IndexMap<String, Value>),
    Failed(String),
    Aborted(String),
    Paused,
    Vanished,
}

/// Consumes the nested run until its terminal event. A pause ends it: the
/// stream is dropped, which stops the nested run.
async fn wait_for_outcome(mut stream: RunStream) -> NestedOutcome {
    while let Some(event) = stream.next().await {
        match event {
            Event::RunSucceeded { outputs, .. } => return NestedOutcome::Succeeded(outputs),
            Event::RunFailed { error, .. } => return NestedOutcome::Failed(error),
            Event::RunAborted { reason, .. } => return NestedOutcome::Aborted(reason),
            Event::RunPaused { .. } => return NestedOutcome::Paused,
            _ => {}
        }
    }
    NestedOutcome::Vanished
}

impl NestedOutcome {
    fn into_tool_output(self, agent_name: &str) -> ToolOutput {
        match self {
            NestedOutcome::Succeeded(outputs) => success_output(outputs),
            NestedOutcome::Failed(error) => ToolOutput::error(format!("{agent_name} failed: {error}")),
            NestedOutcome::Aborted(reason) => ToolOutput::error(format!("{agent_name} was stopped: {reason}")),
            NestedOutcome::Paused => ToolOutput::error(format!(
                "{agent_name} stopped to ask you something, but {APPROVAL_NOT_SUPPORTED_MESSAGE}"
            )),
            NestedOutcome::Vanished => ToolOutput::error(format!("{agent_name} stopped without reporting a result")),
        }
    }
}

/// Outputs as the tool result: `data` is the outputs object; `text` is the single
/// text output when there is exactly one, otherwise the outputs as JSON.
fn success_output(outputs: IndexMap<String, Value>) -> ToolOutput {
    let text = match outputs.values().next() {
        Some(Value::String(only_text)) if outputs.len() == 1 => only_text.to_string(),
        _ => serde_json::to_string(&outputs).unwrap_or_default(),
    };
    ToolOutput { text, data: Value::from(outputs), is_error: false, images: Vec::new(), ..Default::default() }
}
