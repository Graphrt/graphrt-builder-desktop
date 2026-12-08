//! Puts a recording session on the node registry, the model providers and the tool providers of
//! a run (what `graphrt run --record/--replay` does in the CLI).

use std::collections::BTreeSet;
use std::sync::Arc;

use graphrt_core::tool::ToolRegistry;
use graphrt_core::Registry;
use graphrt_llm::ModelRegistry;
use graphrt_record::Session;

/// Built-in node kinds recorded whole besides the nodes plugins add: they reach the network, a
/// knowledge base, a sandbox or the files of this computer.
const WHOLE_KINDS: [&str; 4] = ["http-request", "knowledge-retrieval", "code", "document-extractor"];

/// The recording a run is made under.
#[derive(Debug, Clone)]
pub struct RecordingPlan {
    pub session: Arc<Session>,
    /// Node kinds that run for real in a replay instead of being served from the recording (what
    /// a healing proves by changing such a node).
    pub run_for_real: Vec<String>,
}

impl RecordingPlan {
    pub fn new(session: Arc<Session>) -> Self {
        Self { session, run_for_real: Vec::new() }
    }

    /// Nodes of `kinds` run for real.
    pub fn running_for_real(mut self, kinds: &[&str]) -> Self {
        self.run_for_real = kinds.iter().map(|kind| (*kind).to_owned()).collect();
        self
    }
}

/// Wraps the nodes: plugin nodes and [`WHOLE_KINDS`] are recorded whole, every node tells its
/// calls which node it is.
pub fn instrument_registry(registry: &mut Registry, plan: &RecordingPlan) {
    let builtin: BTreeSet<String> = crate::flow::builtin_node_registry().kinds().map(str::to_owned).collect();
    let mut recorded: BTreeSet<String> =
        registry.kinds().filter(|kind| !builtin.contains(*kind)).map(str::to_owned).collect();
    recorded.extend(WHOLE_KINDS.iter().map(|kind| (*kind).to_owned()));
    recorded.retain(|kind| !plan.run_for_real.contains(kind));
    graphrt_record::instrument_registry(registry, &plan.session, &recorded);
}

/// Wraps the model providers (a provider the recording used but this computer has no key for is
/// stood in for) and the tool providers.
pub fn instrument_services(models: &mut ModelRegistry, tools: &ToolRegistry, plan: &RecordingPlan) -> ToolRegistry {
    graphrt_record::instrument_models(models, &plan.session);
    graphrt_record::instrument_tools(tools, &plan.session)
}
