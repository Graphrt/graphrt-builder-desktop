//! The guard of a test of a cheaper model ("Try them on this run", `cost::savings`): only the AI
//! model being tried is called for real. Everything else is played from the recording of the run
//! or does not run at all, and nothing is sent, saved or changed anywhere.
//!
//! The test plays the recording in `auto` mode, which makes a call the recording does not have for
//! real. The guard puts itself where that real call would be made: in place of the real step,
//! tool, model or memory behind the recording. When the recording has the call, the guard is never
//! reached. When it is reached, the guard notes where and why, aborts the run at once and never
//! returns: the step is not retried, no error branch runs and no model sees a tool error that could
//! make it try another tool. Model calls of the candidate pass through, any other model does not.
//!
//! What a run can reach, and how each is stopped (see `docs/privacy.md`):
//! - steps of plugins, `http-request`, `code`, `document-extractor`, `knowledge-retrieval` (its
//!   embedding too), sub workflows (`workflow`) and every step kind this list does not name as
//!   [`PLAIN_KINDS`]: recorded whole, played or stopped ([`guard_registry`]);
//! - `human-input`: stops the test, as an approval ([`StopWhy::Approval`]); an approval a tool
//!   asks for pauses the run, which ends the test the same way (`savings::try_models`);
//! - tools and MCP tools, agents used as tools (the `agents` provider), file tools, plugin tools
//!   and tool lists, also of providers the recording has and this run does not: played or stopped
//!   ([`guard_tools`]);
//! - AI models: only the candidate goes out ([`guard_models`]);
//! - long term memory: notes are read, never written, moved or counted as used ([`TrialMemories`]);
//! - helper agents: their steps are all stopped before the first one runs ([`block_every_step`]).

use std::collections::BTreeSet;
use std::future::Future;
use std::sync::{Arc, Mutex, OnceLock};

use futures::future::BoxFuture;
use graphrt_core::memory::{
    ExtractedFacts, ForgetTarget, Memories, MemoryBank, MemoryError, MemoryHit, MemoryQuery, MemoryRecord, MemoryScope,
    MemorySource, NewMemory,
};
use graphrt_core::node::{Node, NodeContext, NodeResult, NodeRole, Registry};
use graphrt_core::tool::{ToolCallContext, ToolError, ToolOutput, ToolRegistry, ToolRuntime, ToolSpec};
use graphrt_core::{RunHandle, Selector};
use graphrt_llm::types::{ChatModel, ChatRequest, ChatStream};
use graphrt_llm::{LlmError, ModelRegistry};
use graphrt_record::{Kind, Recording, Session};

/// Built-in step kinds that run as they are in a test: they work only on the values of the run
/// (or wait, or call a model or a tool through the guarded services). Every other kind is played
/// from the recording or stops the test, so a kind graphrt adds later is safe until it is named here.
/// A name counts only when it is also a built-in kind of this build ([`recorded_kinds`]): a plugin
/// step that takes such a name is still played.
pub const PLAIN_KINDS: [&str; 23] = [
    "start",
    "end",
    "answer",
    "if-else",
    "variable-aggregator",
    "assigner",
    "variable-assigner",
    "list-operator",
    "iteration",
    "iteration-start",
    "loop",
    "loop-start",
    "loop-end",
    "template-transform",
    "fact-set",
    "rule-check",
    "text-check",
    "delay",
    // A `tool` step calls its tool through the guarded tool registry.
    "tool",
    // Model steps call models and tools through the guarded registries.
    "llm",
    "agent",
    "parameter-extractor",
    "question-classifier",
];

/// Step kinds that wait for a person: the test stops there, as at an approval.
pub const APPROVAL_KINDS: [&str; 1] = ["human-input"];

/// Why a test stopped before the end of the run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StopWhy {
    /// The recording has this step or this call, with another input: what came before it was
    /// different (the model wrote something else).
    Changed,
    /// The recording has no call of this step at all.
    Missing,
    /// The step waits for a person.
    Approval,
    /// The step asked a helper agent: helper agents are not part of a recording.
    Helper,
    /// The step called another AI model than the one tried.
    OtherModel,
    /// The step wanted to save to the agent's memory.
    MemoryWrite,
}

/// Where and why a test stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrialStop {
    /// The step (node id), when it is known.
    pub step: Option<String>,
    pub why: StopWhy,
}

/// The guard of one test run of one candidate model.
#[derive(Debug)]
pub struct TrialGuard {
    /// The provider of the model being tried, as the model registry of the run names it.
    provider: String,
    candidate: String,
    /// The steps the recording has a whole call of, and its tool calls as (step, `provider/tool`),
    /// to tell a changed call from a missing one.
    recorded_steps: BTreeSet<String>,
    recorded_tools: BTreeSet<(Option<String>, String)>,
    handle: OnceLock<RunHandle>,
    stop: Mutex<Option<TrialStop>>,
}

/// `provider/name` and `name` are the same model.
fn bare(model: &str) -> &str {
    model.rsplit_once('/').map_or(model, |(_, name)| name)
}

impl TrialGuard {
    /// A guard that lets calls to the model `candidate` at `provider` out, for a run played from
    /// `recording`.
    pub fn new(provider: &str, candidate: &str, recording: &Recording) -> Arc<Self> {
        let recorded_steps = recording
            .entries
            .iter()
            .filter(|entry| entry.kind == Kind::Node)
            .filter_map(|entry| entry.node.clone())
            .collect();
        let recorded_tools = recording
            .entries
            .iter()
            .filter(|entry| matches!(entry.kind, Kind::Tool | Kind::Tools))
            .map(|entry| (entry.node.clone(), entry.target.clone()))
            .collect();
        Arc::new(Self {
            provider: provider.to_owned(),
            candidate: candidate.to_owned(),
            recorded_steps,
            recorded_tools,
            handle: OnceLock::new(),
            stop: Mutex::new(None),
        })
    }

    /// Whether the recording has a whole call of `step`.
    fn has_step(&self, step: &str) -> bool {
        self.recorded_steps.contains(step)
    }

    /// Whether the recording has a call of `target` (`provider/tool`, or a provider for its
    /// tool list) made by `step`.
    fn has_tool(&self, step: Option<&str>, target: &str) -> bool {
        self.recorded_tools.iter().any(|(at, recorded)| recorded == target && at.as_deref() == step)
    }

    /// The run to abort when the test stops. Given before the run starts; a stop that came
    /// earlier aborts it at once.
    pub fn attach(&self, handle: RunHandle) {
        let reason = self.stopped().map(|_| "the test stopped: the recording does not have this step");
        let handle = self.handle.get_or_init(|| handle);
        if let Some(reason) = reason {
            handle.abort(reason);
        }
    }

    /// Where the test stopped, if it did.
    pub fn stopped(&self) -> Option<TrialStop> {
        match self.stop.lock() {
            Ok(stop) => stop.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    /// Note the first stop and abort the run.
    pub fn stop(&self, step: Option<String>, why: StopWhy) {
        {
            let mut stop = match self.stop.lock() {
                Ok(stop) => stop,
                Err(poisoned) => poisoned.into_inner(),
            };
            if stop.is_none() {
                *stop = Some(TrialStop { step, why });
            }
        }
        if let Some(handle) = self.handle.get() {
            handle.abort("the test stopped: the recording does not have this step");
        }
    }

    /// Stops the test and waits for the abort, which drops the waiting step: the call never
    /// returns, so nothing can retry it, branch on its error or hand it to a model.
    fn halt<T: Send + 'static>(&self, step: Option<String>, why: StopWhy) -> impl Future<Output = T> + Send + 'static {
        self.stop(step, why);
        std::future::pending()
    }

    /// Whether a call of `model` through the provider `provider` is the model being tried.
    fn is_candidate(&self, provider: &str, model: &str) -> bool {
        provider == self.provider && bare(model) == bare(&self.candidate)
    }
}

/// The node the current call belongs to, as the recording knows it.
fn current_step() -> Option<String> {
    graphrt_record::scope::current().map(|node| node.to_string())
}

/// A step that may not run for real in a test.
#[derive(Debug)]
struct StoppingNode {
    inner: Arc<dyn Node>,
    guard: Arc<TrialGuard>,
    why: StopWhy,
}

impl Node for StoppingNode {
    fn role(&self) -> NodeRole {
        self.inner.role()
    }

    fn run(&self, ctx: NodeContext) -> BoxFuture<'_, NodeResult> {
        // A helper agent's step: the step of the agent that asked it (still the current scope).
        let (step, why) = match self.why {
            StopWhy::Helper => (current_step(), StopWhy::Helper),
            StopWhy::Changed | StopWhy::Missing => {
                let step = ctx.node_id.to_string();
                let why = if self.guard.has_step(&step) { StopWhy::Changed } else { StopWhy::Missing };
                (Some(step), why)
            }
            ref other => (Some(ctx.node_id.to_string()), other.clone()),
        };
        Box::pin(self.guard.halt(step, why))
    }

    fn inputs(&self) -> Vec<Selector> {
        self.inner.inputs()
    }

    fn branch_handles(&self) -> Option<Vec<String>> {
        self.inner.branch_handles()
    }

    fn tracks_turns(&self) -> bool {
        self.inner.tracks_turns()
    }
}

fn stop_kind(registry: &mut Registry, kind: &str, guard: &Arc<TrialGuard>, why: StopWhy) {
    let guard = Arc::clone(guard);
    registry.wrap_kind(kind, move |_, inner| {
        Arc::new(StoppingNode { inner, guard: Arc::clone(&guard), why: why.clone() }) as Arc<dyn Node>
    });
}

/// The kinds of `registry` a test records whole: all but the built-in kinds of [`PLAIN_KINDS`]
/// and [`APPROVAL_KINDS`].
pub fn recorded_kinds(registry: &Registry) -> BTreeSet<String> {
    let builtin: BTreeSet<String> = crate::flow::builtin_node_registry().kinds().map(str::to_owned).collect();
    let plain = |kind: &str| (PLAIN_KINDS.contains(&kind) || APPROVAL_KINDS.contains(&kind)) && builtin.contains(kind);
    registry.kinds().filter(|kind| !plain(kind)).map(str::to_owned).collect()
}

/// Puts the guard behind the steps a test records whole (`recorded`, see [`recorded_kinds`]):
/// the recording plays them, the guard stops the test where it cannot. Steps that wait for a
/// person stop it at once.
pub fn guard_registry(registry: &mut Registry, recorded: &BTreeSet<String>, guard: &Arc<TrialGuard>) {
    for kind in recorded {
        stop_kind(registry, kind, guard, StopWhy::Missing);
    }
    for kind in APPROVAL_KINDS {
        stop_kind(registry, kind, guard, StopWhy::Approval);
    }
}

/// Every step of `registry` stops the test before it runs (the steps of a helper agent).
pub fn block_every_step(registry: &mut Registry, guard: &Arc<TrialGuard>) {
    let kinds: Vec<String> = registry.kinds().map(str::to_owned).collect();
    for kind in kinds {
        stop_kind(registry, &kind, guard, StopWhy::Helper);
    }
}

/// A tool provider that may not run for real in a test.
#[derive(Debug)]
struct StoppingTools {
    provider: String,
    inner: Option<Arc<dyn ToolRuntime>>,
    guard: Arc<TrialGuard>,
}

impl StoppingTools {
    /// Stops at the call of `target` by the current step: changed when the recording has such a
    /// call of that step, missing when it has none.
    fn halt<T: Send + 'static>(&self, target: &str) -> impl Future<Output = T> + Send + 'static {
        let step = current_step();
        let why = if self.guard.has_tool(step.as_deref(), target) { StopWhy::Changed } else { StopWhy::Missing };
        self.guard.halt(step, why)
    }
}

impl ToolRuntime for StoppingTools {
    fn list(&self) -> BoxFuture<'_, Result<Vec<ToolSpec>, ToolError>> {
        Box::pin(self.halt(&self.provider))
    }

    fn call<'a>(
        &'a self,
        name: &'a str,
        _arguments: serde_json::Value,
        _context: &'a ToolCallContext,
    ) -> BoxFuture<'a, Result<ToolOutput, ToolError>> {
        Box::pin(self.halt(&format!("{}/{name}", self.provider)))
    }

    fn accepts_secrets(&self) -> bool {
        // As the provider of the run says: what the recording plays does not depend on it.
        self.inner.as_ref().is_some_and(|inner| inner.accepts_secrets())
    }
}

/// `tools` with the guard behind every provider, and behind the providers the recording of
/// `session` has calls of that this run does not have (so a call of theirs also stops the test).
pub fn guard_tools(tools: &ToolRegistry, session: &Session, guard: &Arc<TrialGuard>) -> ToolRegistry {
    let mut guarded = ToolRegistry::new();
    for (name, runtime) in tools.providers() {
        let stopping =
            StoppingTools { provider: name.to_string(), inner: Some(Arc::clone(runtime)), guard: Arc::clone(guard) };
        guarded.add(name, Arc::new(stopping));
    }
    let mut recorded = session.targets(Kind::Tools);
    recorded.extend(
        session
            .targets(Kind::Tool)
            .iter()
            .filter_map(|target| target.split_once('/').map(|(provider, _)| provider.to_owned())),
    );
    for provider in recorded {
        if guarded.get(&provider).is_none() {
            let stopping = StoppingTools { provider: provider.clone(), inner: None, guard: Arc::clone(guard) };
            guarded.add(provider, Arc::new(stopping));
        }
    }
    guarded
}

/// A model provider of a test: the candidate goes out, any other model stops the test, also the
/// same model name at another provider.
#[derive(Debug)]
struct CandidateOnly {
    /// The provider this wraps, as the registry names it.
    provider: String,
    inner: Option<Arc<dyn ChatModel>>,
    guard: Arc<TrialGuard>,
}

impl ChatModel for CandidateOnly {
    fn chat(&self, request: ChatRequest) -> BoxFuture<'_, Result<ChatStream, LlmError>> {
        let inner = self.inner.as_ref().filter(|_| self.guard.is_candidate(&self.provider, &request.model));
        match inner {
            Some(inner) => inner.chat(request),
            None => Box::pin(self.guard.halt(current_step(), StopWhy::OtherModel)),
        }
    }

    fn default_max_tokens(&self) -> Option<u32> {
        self.inner.as_ref().and_then(|inner| inner.default_max_tokens())
    }

    fn param_dialect(&self) -> Option<graphrt_llm::params::ParamDialect> {
        self.inner.as_ref().and_then(|inner| inner.param_dialect())
    }
}

/// Puts the guard behind every model provider of `models`, and behind the providers the recording
/// of `session` has calls of that this run does not have.
pub fn guard_models(models: &mut ModelRegistry, session: &Session, guard: &Arc<TrialGuard>) {
    // The provider of the test as the registry names it (a recorded name may be an alias).
    let tried = models.resolve(&guard.provider).unwrap_or(&guard.provider).to_owned();
    let names: Vec<String> = models.names().map(str::to_owned).collect();
    for name in names {
        if let Ok(model) = models.get(&name) {
            let provider = if name == tried { guard.provider.clone() } else { name.clone() };
            models.add(name, Arc::new(CandidateOnly { provider, inner: Some(model), guard: Arc::clone(guard) }));
        }
    }
    for provider in session.targets(Kind::Model) {
        if !models.has(&provider) {
            let stand_in = CandidateOnly { provider: provider.clone(), inner: None, guard: Arc::clone(guard) };
            models.add(provider, Arc::new(stand_in));
        }
    }
}

/// The memory of a test: notes are found as in any run, nothing is saved, removed or moved.
#[derive(Debug)]
pub struct TrialMemories {
    inner: Arc<dyn MemoryBank>,
    guard: Arc<TrialGuard>,
}

impl TrialMemories {
    /// `memories` for a test under `guard`.
    pub fn wrap(memories: Memories, guard: &Arc<TrialGuard>) -> Memories {
        Memories::new(Arc::new(Self { inner: memories.0, guard: Arc::clone(guard) }))
    }
}

impl MemoryBank for TrialMemories {
    fn remember<'a>(
        &'a self,
        _scope: &'a MemoryScope,
        _note: NewMemory,
    ) -> BoxFuture<'a, Result<MemoryRecord, MemoryError>> {
        Box::pin(self.guard.halt(current_step(), StopWhy::MemoryWrite))
    }

    fn recall<'a>(
        &'a self,
        scope: &'a MemoryScope,
        query: &'a MemoryQuery,
    ) -> BoxFuture<'a, Result<Vec<MemoryHit>, MemoryError>> {
        // Found notes are not counted as used either: the store keeps that count.
        let mut query = query.clone();
        query.touch = false;
        Box::pin(async move { self.inner.recall(scope, &query).await })
    }

    fn forget<'a>(
        &'a self,
        _scope: &'a MemoryScope,
        _target: &'a ForgetTarget,
        _source: &'a MemorySource,
    ) -> BoxFuture<'a, Result<usize, MemoryError>> {
        Box::pin(self.guard.halt(current_step(), StopWhy::MemoryWrite))
    }

    fn adopt<'a>(
        &'a self,
        _scope: &'a MemoryScope,
        _source: &'a MemorySource,
    ) -> BoxFuture<'a, Result<bool, MemoryError>> {
        // Old notes stay where they are: the test moves nothing.
        Box::pin(async { Ok(false) })
    }

    fn keeps_graph(&self) -> bool {
        self.inner.keeps_graph()
    }

    fn known_entities<'a>(
        &'a self,
        scope: &'a MemoryScope,
        limit: usize,
    ) -> BoxFuture<'a, Result<Vec<String>, MemoryError>> {
        self.inner.known_entities(scope, limit)
    }

    fn link<'a>(
        &'a self,
        _scope: &'a MemoryScope,
        _note_id: &'a str,
        _facts: ExtractedFacts,
    ) -> BoxFuture<'a, Result<usize, MemoryError>> {
        Box::pin(self.guard.halt(current_step(), StopWhy::MemoryWrite))
    }
}
