//! Puts a recording session on the node registry, the model providers and the tool providers of
//! a run (what `graphrt run --record/--replay` does in the CLI).

use std::collections::BTreeSet;
use std::sync::Arc;

use graphrt_core::tool::ToolRegistry;
use graphrt_core::Registry;
use graphrt_llm::ModelRegistry;
use graphrt_record::Session;

use super::trial::{self, TrialGuard};

/// Built-in node kinds recorded whole besides the nodes plugins add: they reach the network, a
/// knowledge base, a sandbox or the files of this computer.
pub(crate) const WHOLE_KINDS: [&str; 4] = ["http-request", "knowledge-retrieval", "code", "document-extractor"];

/// The recording a run is made under.
#[derive(Debug, Clone)]
pub struct RecordingPlan {
    pub session: Arc<Session>,
    /// Node kinds that run for real in a replay instead of being served from the recording (what
    /// a healing proves by changing such a node).
    pub run_for_real: Vec<String>,
    /// The test of a cheaper model: only that model is called for real (see [`trial`]).
    pub trial: Option<Arc<TrialGuard>>,
    /// The engine of a helper agent in such a test: none of its steps may run.
    pub helper: bool,
    /// The run is the owner's (`sys.user_id`): a run started in the app. A test of a run from a
    /// schedule or a chain is for nobody in particular, as that run was.
    pub as_person: bool,
}

impl RecordingPlan {
    pub fn new(session: Arc<Session>) -> Self {
        Self { session, run_for_real: Vec::new(), trial: None, helper: false, as_person: true }
    }

    /// The test of a cheaper model under `guard`: the recording plays every step and tool it has,
    /// the model being tried is called for real, and anything else stops the test.
    pub fn for_trial(session: Arc<Session>, guard: Arc<TrialGuard>) -> Self {
        Self { session, run_for_real: Vec::new(), trial: Some(guard), helper: false, as_person: true }
    }

    /// The run is the owner's (`true`, a run started in the app) or nobody's in particular.
    pub fn as_person(mut self, as_person: bool) -> Self {
        self.as_person = as_person;
        self
    }

    /// The plan of a helper agent of this run, or `None` when the helper runs as in any run: in a
    /// test, a helper agent stops the test before its first step.
    pub fn for_helper(&self) -> Option<Self> {
        self.trial.as_ref().map(|_| Self { helper: true, ..self.clone() })
    }

    /// Nodes of `kinds` run for real.
    pub fn running_for_real(mut self, kinds: &[&str]) -> Self {
        self.run_for_real = kinds.iter().map(|kind| (*kind).to_owned()).collect();
        self
    }
}

/// Wraps the nodes: plugin nodes and [`WHOLE_KINDS`] are recorded whole, every node tells its
/// calls which node it is.
///
/// In the test of a cheaper model every step kind but the plain ones ([`trial::PLAIN_KINDS`]) is
/// recorded whole, with the guard behind it, and a helper agent's steps all stop the test.
pub fn instrument_registry(registry: &mut Registry, plan: &RecordingPlan) {
    if let (Some(guard), true) = (&plan.trial, plan.helper) {
        trial::block_every_step(registry, guard);
        return;
    }
    let recorded = match &plan.trial {
        Some(guard) => {
            let recorded = trial::recorded_kinds(registry);
            trial::guard_registry(registry, &recorded, guard);
            recorded
        }
        None => {
            let builtin: BTreeSet<String> = crate::flow::builtin_node_registry().kinds().map(str::to_owned).collect();
            let mut recorded: BTreeSet<String> =
                registry.kinds().filter(|kind| !builtin.contains(*kind)).map(str::to_owned).collect();
            recorded.extend(WHOLE_KINDS.iter().map(|kind| (*kind).to_owned()));
            recorded.retain(|kind| !plan.run_for_real.contains(kind));
            recorded
        }
    };
    graphrt_record::instrument_registry(registry, &plan.session, &recorded);
}

/// Wraps the model providers (a provider the recording used but this computer has no key for is
/// stood in for) and the tool providers.
///
/// In the test of a cheaper model the guard stands behind them: only the model being tried is
/// called for real, a tool call the recording does not have stops the test.
pub fn instrument_services(models: &mut ModelRegistry, tools: &ToolRegistry, plan: &RecordingPlan) -> ToolRegistry {
    let guarded_tools;
    let tools = match &plan.trial {
        Some(guard) => {
            trial::guard_models(models, &plan.session, guard);
            guarded_tools = trial::guard_tools(tools, &plan.session, guard);
            &guarded_tools
        }
        None => tools,
    };
    graphrt_record::instrument_models(models, &plan.session);
    graphrt_record::instrument_tools(tools, &plan.session)
}
