//! What one run spent against its agent's spending limit, for the Run result screen.
//!
//! Tokens are summed from the `usage` of steps that finished (helper agents' steps
//! included: they run in the same run under their own frame). The money is an estimate:
//! each step's tokens at the list price of its model (`engine::prices`), the model read from
//! the workflow the step belongs to (the agent's version of the run, or the helper agent's
//! current version for a step under a helper's frame). A call that failed over to a backup model
//! (`model_failover` progress) is priced at the backup's price: graphrt reports no tokens per
//! call, so a step whose calls were answered by both is split by its calls (an agent's turns,
//! `agent_step`). It is `None` when a paid model has no price: the cost of the steps on priced models is then
//! kept apart, with the models whose price is not known, so no screen shows that part as the whole
//! cost. Whether the limit was reached comes from graphrt: a `budget` progress event (the
//! last answer was given without tools) or a run that failed with `limit_exceeded`.

use std::collections::HashMap;

use serde::Serialize;
use serde_json::Value as Json;

use crate::engine::spending::{self, SpendingLimit};
use crate::error::AppResult;
use crate::storage::models::Run;
use crate::storage::Database;

/// Container steps whose usage repeats their body's.
const CONTAINER_NODE_KINDS: &[&str] = &["iteration", "loop"];
/// Step kinds that call a model and name it in `model`.
const MODEL_NODE_KINDS: &[&str] = &["agent", "llm", "question-classifier", "parameter-extractor"];

/// Keep `src/api/runSummaryTypes.ts` in sync.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunBudget {
    pub tokens_used: u64,
    /// In millionths of a dollar; `None` when a step used a paid model without a known price.
    pub estimated_cost_micros: Option<u64>,
    /// What the steps on models with a known price cost, in millionths of a dollar. The whole cost only when
    /// `estimated_cost_micros` is set; otherwise a part of it.
    pub priced_cost_micros: u64,
    /// The paid models this run used that the app has no price for (names as the steps have them, sorted). A step
    /// whose model cannot be named makes the cost unknown without a name here.
    pub unpriced_models: Vec<String>,
    /// The agent's limit now (it applies to its next runs too).
    pub limit: SpendingLimit,
    /// graphrt stopped the run, or made its last answer without tools, at the limit.
    pub limit_reached: bool,
}

/// The budget of a stored run from its events.
///
/// # Errors
/// `Database` when the agent's flows or limit cannot be read.
pub fn run_budget(db: &Database, run: &Run, events: &[Json]) -> AppResult<RunBudget> {
    let limit = spending::load(db, &run.agent_id)?;
    let mut models = ModelsByFlow::new(db, run)?;
    let mut tokens_used = 0_u64;
    let mut priced_cost_micros = 0_u64;
    let mut cost_known = true;
    let mut unpriced_models: Vec<String> = Vec::new();
    let mut kinds: HashMap<String, String> = HashMap::new();
    let mut calls: HashMap<String, StepCalls> = HashMap::new();
    let mut limit_reached = run.error_message.as_deref().is_some_and(is_budget_stop);
    let mut run_usage: Option<graphrt_core::Usage> = None;
    // What the steps that finished used, per kind of token: the rest of the run's total is what
    // failed steps used (graphrt reports their tokens only in the run's total).
    let mut steps_usage = graphrt_core::Usage::default();
    // Model steps that started and have not finished (exec id -> model): once the run has ended,
    // those left over failed, or were stopped by a limit or by another step failing (graphrt writes
    // no `node_failed` then), and their tokens are in that rest.
    let mut open_steps: HashMap<String, (String, String)> = HashMap::new();
    // Prices are the ones of the run's day: a model whose price changed since keeps the cost it had.
    let day = chrono::DateTime::parse_from_rfc3339(&run.started_at)
        .map(|started| started.date_naive())
        .unwrap_or_else(|_| crate::model_lifecycle::today());
    for event in events {
        let text = |name: &str| event.get(name).and_then(Json::as_str);
        match text("type") {
            Some("node_started") => {
                if let (Some(exec_id), Some(kind)) = (text("exec_id"), text("kind")) {
                    kinds.insert(exec_id.to_owned(), kind.to_owned());
                    if !CONTAINER_NODE_KINDS.contains(&kind) {
                        let model =
                            models.model_of(text("frame").unwrap_or_default(), text("node_id").unwrap_or_default());
                        if let Some(model) = model {
                            open_steps.insert(exec_id.to_owned(), model);
                        }
                    }
                }
            }
            Some("node_progress") if text("name") == Some("budget") => {
                limit_reached |= event.pointer("/data/final_turn").and_then(Json::as_bool) == Some(true);
            }
            Some("node_progress") if text("name") == Some("agent_step") => {
                if let Some(exec_id) = text("exec_id") {
                    calls.entry(exec_id.to_owned()).or_default().turns += 1;
                }
            }
            // `{provider, model, failed}` when a backup answered (`{skipped}` names unusable ones).
            Some("node_progress") if text("name") == Some("model_failover") => {
                let answered = |field: &str| event.pointer(&format!("/data/{field}")).and_then(Json::as_str);
                if let (Some(exec_id), Some(provider), Some(model)) =
                    (text("exec_id"), answered("provider"), answered("model"))
                {
                    calls.entry(exec_id.to_owned()).or_default().backups.push((provider.to_owned(), model.to_owned()));
                }
            }
            // `limit_exceeded` is also the step, depth and time limits: only the budget's own words count.
            Some("node_failed") if text("error_type") == Some("limit_exceeded") => {
                limit_reached |= text("error").is_some_and(is_budget_stop);
            }
            // The run's own total also counts steps that failed (a step stopped at the limit).
            Some("run_succeeded" | "run_failed") => {
                if let Some(usage) = event.get("usage").and_then(read_usage) {
                    if run_usage.as_ref().is_none_or(|known| billable(&usage) > billable(known)) {
                        run_usage = Some(usage);
                    }
                }
            }
            Some("node_succeeded") => {
                if let Some(exec_id) = text("exec_id") {
                    open_steps.remove(exec_id);
                }
                let kind = text("exec_id").and_then(|exec_id| kinds.get(exec_id)).map(String::as_str);
                if kind.is_some_and(|kind| CONTAINER_NODE_KINDS.contains(&kind)) {
                    continue;
                }
                let Some(usage) = event.get("usage").and_then(read_usage) else { continue };
                tokens_used = tokens_used.saturating_add(billable(&usage));
                steps_usage.prompt_tokens = steps_usage.prompt_tokens.saturating_add(usage.prompt_tokens);
                steps_usage.completion_tokens = steps_usage.completion_tokens.saturating_add(usage.completion_tokens);
                steps_usage.total_tokens = steps_usage.total_tokens.saturating_add(usage.total_tokens);
                let model = models.model_of(text("frame").unwrap_or_default(), text("node_id").unwrap_or_default());
                let step_calls = text("exec_id").and_then(|exec_id| calls.get(exec_id)).cloned().unwrap_or_default();
                // A step that used tokens with a model nobody can name has an unknown cost.
                let Some(model) = model else {
                    cost_known = false;
                    continue;
                };
                let step_cost = step_calls.cost(&model, &usage, day);
                priced_cost_micros = priced_cost_micros.saturating_add(step_cost.priced_micros);
                for name in step_cost.unpriced {
                    cost_known = false;
                    if !unpriced_models.contains(&name) {
                        unpriced_models.push(name);
                    }
                }
            }
            _ => {}
        }
    }
    // The run has ended (only an ended run has a total): tokens of its total that no finished step
    // reported were used by the model steps left over, by their own model or by a backup that
    // answered some of their calls. (Without such a step the rest is left as before.)
    let mut failed_models: Vec<(String, String)> = Vec::new();
    for (exec_id, model) in &open_steps {
        let backups = calls.get(exec_id).map(|step| step.backups.as_slice()).unwrap_or_default();
        for model in std::iter::once(model).chain(backups) {
            if !failed_models.contains(model) {
                failed_models.push(model.clone());
            }
        }
    }
    if let (Some(run_usage), false) = (&run_usage, failed_models.is_empty()) {
        if billable(run_usage) > tokens_used {
            let rest = graphrt_core::Usage {
                prompt_tokens: run_usage.prompt_tokens.saturating_sub(steps_usage.prompt_tokens),
                completion_tokens: run_usage.completion_tokens.saturating_sub(steps_usage.completion_tokens),
                total_tokens: run_usage.total_tokens.saturating_sub(steps_usage.total_tokens),
                ..Default::default()
            };
            match failed_costs(&failed_models, &rest, day) {
                FailedCost::Priced(cost) => priced_cost_micros = priced_cost_micros.saturating_add(cost),
                FailedCost::Unpriced(names) => {
                    cost_known = false;
                    for name in names {
                        if !unpriced_models.contains(&name) {
                            unpriced_models.push(name);
                        }
                    }
                }
                FailedCost::Unknown => cost_known = false,
            }
        }
    }
    let run_tokens = run_usage.as_ref().map_or(0, billable);
    let tokens_used = tokens_used.max(run_tokens);
    unpriced_models.sort();
    Ok(RunBudget {
        tokens_used,
        estimated_cost_micros: cost_known.then_some(priced_cost_micros),
        priced_cost_micros,
        unpriced_models,
        limit,
        limit_reached,
    })
}

/// What the tokens of failed model steps cost (graphrt reports them only in the run's total).
#[derive(Debug, PartialEq, Eq)]
enum FailedCost {
    /// All at one priced model, or all on this computer.
    Priced(u64),
    /// Paid models without a price used some of them.
    Unpriced(Vec<String>),
    /// They cannot be put on one model: several priced ones failed.
    Unknown,
}

/// The cost of `rest`, the tokens failed steps used, from the models of the steps that failed.
fn failed_costs(failed_models: &[(String, String)], rest: &graphrt_core::Usage, day: chrono::NaiveDate) -> FailedCost {
    let unpriced: Vec<String> = failed_models
        .iter()
        .filter(|(provider, name)| price_of(provider, name, rest, day).is_none())
        .map(|(_, name)| name.clone())
        .collect();
    if !unpriced.is_empty() {
        return FailedCost::Unpriced(unpriced);
    }
    let paid: Vec<&(String, String)> =
        failed_models.iter().filter(|(provider, _)| crate::engine::prices::is_paid_provider(provider)).collect();
    match paid.as_slice() {
        // Only models on this computer failed.
        [] => FailedCost::Priced(0),
        [(provider, name)] => price_of(provider, name, rest, day).map_or(FailedCost::Unknown, FailedCost::Priced),
        _ => FailedCost::Unknown,
    }
}

impl RunBudget {
    /// The budget of a replay: it gave back the recorded answers and called no AI model, so
    /// it cost nothing (its tokens are the recorded run's).
    pub fn for_a_replay(self) -> Self {
        Self { estimated_cost_micros: Some(0), priced_cost_micros: 0, unpriced_models: Vec::new(), ..self }
    }
}

/// The cost of one step's calls: the part on models with a price, and the models without one.
#[derive(Debug, Default, PartialEq, Eq)]
struct StepCost {
    priced_micros: u64,
    unpriced: Vec<String>,
}

impl StepCost {
    fn add(&mut self, model: &(String, String), usage: &graphrt_core::Usage, day: chrono::NaiveDate) {
        match price_of(&model.0, &model.1, usage, day) {
            Some(cost) => self.priced_micros = self.priced_micros.saturating_add(cost),
            None => {
                if !self.unpriced.contains(&model.1) {
                    self.unpriced.push(model.1.clone());
                }
            }
        }
    }
}

/// The model calls of one step: its turns (agents report each one) and the backup models that
/// answered calls that failed over, one entry per such call.
#[derive(Debug, Clone, Default)]
struct StepCalls {
    turns: u64,
    backups: Vec<(String, String)>,
}

impl StepCalls {
    /// The cost of the step's `usage`: at `main`'s price, except the share of the calls a backup
    /// answered, at that backup's price. A paid model without a price is named instead.
    fn cost(&self, main: &(String, String), usage: &graphrt_core::Usage, day: chrono::NaiveDate) -> StepCost {
        let mut cost = StepCost::default();
        if self.backups.is_empty() {
            cost.add(main, usage, day);
            return cost;
        }
        let calls = self.turns.max(self.backups.len() as u64).max(1);
        let mut by_model: Vec<(&(String, String), u64)> = Vec::new();
        for backup in &self.backups {
            match by_model.iter_mut().find(|(model, _)| *model == backup) {
                Some((_, count)) => *count += 1,
                None => by_model.push((backup, 1)),
            }
        }
        let main_calls = calls - self.backups.len() as u64;
        if main_calls > 0 {
            by_model.push((main, main_calls));
        }
        for (model, count) in by_model {
            cost.add(model, &share(usage, count, calls), day);
        }
        cost
    }
}

/// `count` of `calls` of `usage`, rounded down.
fn share(usage: &graphrt_core::Usage, count: u64, calls: u64) -> graphrt_core::Usage {
    let part =
        |tokens: u64| u64::try_from(u128::from(tokens) * u128::from(count) / u128::from(calls)).unwrap_or(tokens);
    graphrt_core::Usage {
        prompt_tokens: part(usage.prompt_tokens),
        completion_tokens: part(usage.completion_tokens),
        total_tokens: part(usage.total_tokens),
        ..Default::default()
    }
}

/// The words graphrt 2.1.1 stops a run at its budget with, each from where it is said. Other
/// `limit_exceeded` errors (the step limit, the nesting depth, the child runs at once) are not the
/// spending limit and are left out.
const BUDGET_STOP_WORDS: &[&str] = &[
    // `graphrt_core::budget::RunBudget::charge`: "token budget of {max} exceeded ({used} used)".
    "token budget of",
    // The same: "cost budget of {max} micro units exceeded ({used} used)".
    "cost budget of",
    // `RunBudget::stop_if_spent` and `RunBudget::released`: "the run's token or cost budget is spent".
    "token or cost budget is spent",
    // `graphrt_llm` before a model call, both cases: "the run's budget does not afford another call
    // to `<provider>/<model>`: ...".
    "the run's budget does not afford another call to",
    // `graphrt_llm` `cut_by_budget`: "the answer of `<provider>/<model>` was cut at the output the run's
    // budget left, and cannot be used cut short".
    "was cut at the output the run's budget left",
    // `graphrt_image` ("... does not afford another image: ...") and `graphrt_rag` metering ("... does
    // not afford embedding with `<model>`: ...").
    "the run's cost budget does not afford",
];

/// Whether `message` is graphrt's word that the run's budget stopped it ([`BUDGET_STOP_WORDS`]).
fn is_budget_stop(message: &str) -> bool {
    BUDGET_STOP_WORDS.iter().any(|words| message.contains(words))
}

fn billable(usage: &graphrt_core::Usage) -> u64 {
    usage.total_tokens.max(usage.prompt_tokens.saturating_add(usage.completion_tokens))
}

fn read_usage(usage: &Json) -> Option<graphrt_core::Usage> {
    let number = |name: &str| usage.get(name).and_then(Json::as_u64).unwrap_or(0);
    let usage = graphrt_core::Usage {
        prompt_tokens: number("prompt_tokens"),
        completion_tokens: number("completion_tokens"),
        total_tokens: number("total_tokens"),
        ..Default::default()
    };
    (usage.total_tokens > 0 || usage.prompt_tokens > 0 || usage.completion_tokens > 0).then_some(usage)
}

/// The cost of `usage` on `provider/name`: `Some(0)` for a model on this computer, `None`
/// for a paid model without a known price. `day`: the run's, whose prices count.
fn price_of(provider: &str, name: &str, usage: &graphrt_core::Usage, day: chrono::NaiveDate) -> Option<u64> {
    if !crate::engine::prices::is_paid_provider(provider) {
        return Some(0);
    }
    // The same price a run's registry and an online copy's price file give this exact name.
    let (input, output) = crate::engine::prices::list_price_on(provider, name, day)?;
    graphrt_llm::registry::Price::new(input, output).ok().map(|price| price.cost_micros(usage))
}

/// The model of each step, per workflow (the run's own, and each helper agent's).
struct ModelsByFlow<'a> {
    db: &'a Database,
    /// Workflow (`""` for the run's own, else the helper agent id) → step id → model.
    flows: HashMap<String, HashMap<String, (String, String)>>,
}

impl<'a> ModelsByFlow<'a> {
    fn new(db: &'a Database, run: &Run) -> AppResult<Self> {
        let agent = db.get_agent(&run.agent_id)?;
        let flow_yaml = crate::engine::flow_for_version(db, &agent, run.agent_version)?;
        let mut flows = HashMap::new();
        flows.insert(String::new(), step_models(&flow_yaml));
        Ok(Self { db, flows })
    }

    fn model_of(&mut self, frame: &str, node_id: &str) -> Option<(String, String)> {
        let workflow = helper_of_frame(frame).unwrap_or_default().to_owned();
        if !self.flows.contains_key(&workflow) {
            let models = match self.db.get_agent(&workflow) {
                Ok(helper) => step_models(&helper.flow_yaml),
                Err(error) => {
                    log::warn!("could not read helper agent {workflow} to price its steps: {error}");
                    HashMap::new()
                }
            };
            self.flows.insert(workflow.clone(), models);
        }
        self.flows.get(&workflow).and_then(|models| models.get(node_id)).cloned()
    }
}

/// The helper agent whose workflow a step of `frame` belongs to: the last segment of the
/// form `<step>.<agent id>[<n>]` (node ids never contain `.`, so a container segment
/// `<step>[<n>]` never matches).
pub(crate) fn helper_of_frame(frame: &str) -> Option<&str> {
    frame.split('/').rev().find_map(|segment| {
        let (_, rest) = segment.split_once('.')?;
        rest.rsplit_once('[').map(|(workflow, _)| workflow)
    })
}

fn step_models(flow_yaml: &str) -> HashMap<String, (String, String)> {
    let Ok(document) = serde_saphyr::from_str::<Json>(flow_yaml) else {
        log::warn!("could not read a workflow to price its steps");
        return HashMap::new();
    };
    let nodes = document
        .pointer("/graph/nodes")
        .or_else(|| document.pointer("/workflow/graph/nodes"))
        .and_then(Json::as_array)
        .cloned()
        .unwrap_or_default();
    nodes
        .iter()
        .filter(|node| node.get("type").and_then(Json::as_str).is_some_and(|kind| MODEL_NODE_KINDS.contains(&kind)))
        .filter_map(|node| {
            let model = node.get("model").or_else(|| node.pointer("/data/model"))?;
            Some((
                node.get("id")?.as_str()?.to_owned(),
                (model.get("provider")?.as_str()?.to_owned(), model.get("name")?.as_str()?.to_owned()),
            ))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::models::{AgentKind, NewAgent, RunStatus, RunTrigger};
    use serde_json::json;

    const LEAD: &str = r#"
version: "1"
name: lead
graph:
  nodes:
    - { id: start, type: start }
    - { id: assistant, type: agent, model: { provider: openai, name: gpt-4o-mini }, query: "hi" }
    - { id: end, type: end, outputs: [{ variable: result, value_selector: [assistant, text] }] }
  edges:
    - { source: start, target: assistant }
    - { source: assistant, target: end }
"#;

    #[test]
    fn a_frame_names_the_helper_its_step_belongs_to() {
        assert_eq!(helper_of_frame(""), None);
        assert_eq!(helper_of_frame("review[2]"), None);
        assert_eq!(helper_of_frame("assistant.3f2a-b1[0]"), Some("3f2a-b1"));
        assert_eq!(helper_of_frame("outer[1]/assistant.abc[0]/inner[3]"), Some("abc"));
        assert_eq!(helper_of_frame("a.first[0]/b.second[1]"), Some("second"));
    }

    #[test]
    fn tokens_of_the_run_and_its_helper_are_counted_and_priced_by_their_own_model() {
        let db = Database::open_in_memory().unwrap();
        let helper_flow = LEAD.replace("gpt-4o-mini", "llama3.2").replace("provider: openai", "provider: ollama");
        let helper = db
            .create_agent(NewAgent {
                name: "Helper".into(),
                kind: AgentKind::Task,
                description: String::new(),
                flow_yaml: helper_flow,
            })
            .unwrap();
        let lead = db
            .create_agent(NewAgent {
                name: "Lead".into(),
                kind: AgentKind::Task,
                description: String::new(),
                flow_yaml: LEAD.into(),
            })
            .unwrap();
        spending::save(&db, &lead.id, SpendingLimit { max_total_tokens: Some(5_000), max_cost_micros: None }).unwrap();
        let run = db.insert_run(&lead.id, lead.current_version, RunTrigger::Test).unwrap();
        let helper_frame = format!("assistant.{}[0]", helper.id);
        let events = vec![
            json!({"type": "node_started", "frame": "", "node_id": "assistant", "exec_id": "e1", "kind": "agent"}),
            json!({"type": "node_started", "frame": helper_frame, "node_id": "assistant", "exec_id": "e2", "kind": "agent"}),
            json!({"type": "node_succeeded", "frame": helper_frame, "node_id": "assistant", "exec_id": "e2",
                   "usage": {"prompt_tokens": 500, "completion_tokens": 500, "total_tokens": 1000}}),
            json!({"type": "node_progress", "frame": "", "node_id": "assistant", "exec_id": "e1", "name": "budget", "data": {"iteration": 3, "final_turn": true}}),
            json!({"type": "node_succeeded", "frame": "", "node_id": "assistant", "exec_id": "e1",
                   "usage": {"prompt_tokens": 1000, "completion_tokens": 1000, "total_tokens": 2000}}),
        ];

        let budget = run_budget(&db, &run, &events).unwrap();

        assert_eq!(budget.tokens_used, 3_000);
        // gpt-4o-mini: 1 000 in and 1 000 out are 750 micro-dollars; the helper's local model is free.
        assert_eq!(budget.estimated_cost_micros, Some(750));
        assert_eq!(budget.limit.max_total_tokens, Some(5_000));
        assert!(budget.limit_reached);
    }

    #[test]
    fn calls_a_backup_model_answered_are_priced_at_the_backups_price() {
        let db = Database::open_in_memory().unwrap();
        let lead = db
            .create_agent(NewAgent {
                name: "Lead".into(),
                kind: AgentKind::Task,
                description: String::new(),
                flow_yaml: LEAD.into(),
            })
            .unwrap();
        let run = db.insert_run(&lead.id, lead.current_version, RunTrigger::Test).unwrap();
        let claude = crate::bedrock::DEFAULT_MODELS[0];
        let failover = json!({"type": "node_progress", "frame": "", "node_id": "assistant", "exec_id": "e1",
            "name": "model_failover", "data": {"provider": "bedrock", "model": claude,
            "failed": [{"provider": "openai", "model": "gpt-4o-mini", "reason": "server error (503)"}]}});
        let step = json!({"type": "node_progress", "frame": "", "node_id": "assistant", "exec_id": "e1", "name": "agent_step", "data": {}});
        let done = json!({"type": "node_succeeded", "frame": "", "node_id": "assistant", "exec_id": "e1",
            "usage": {"prompt_tokens": 1000, "completion_tokens": 1000, "total_tokens": 2000}});
        let started =
            json!({"type": "node_started", "frame": "", "node_id": "assistant", "exec_id": "e1", "kind": "agent"});

        // Both turns answered by Claude on Bedrock: 1 000 in and 1 000 out are 1 000 + 5 000.
        let events =
            vec![started.clone(), step.clone(), failover.clone(), step.clone(), failover.clone(), done.clone()];
        assert_eq!(run_budget(&db, &run, &events).unwrap().estimated_cost_micros, Some(6_000));
        // The first turn on OpenAI, the second on Claude: half of the tokens at each price.
        let events = vec![started.clone(), step.clone(), step, failover.clone(), done.clone()];
        assert_eq!(run_budget(&db, &run, &events).unwrap().estimated_cost_micros, Some(375 + 3_000));
        // An llm step reports no turns: its one call failed over.
        let events = vec![started, failover, done];
        assert_eq!(run_budget(&db, &run, &events).unwrap().estimated_cost_micros, Some(6_000));
    }

    #[test]
    fn a_paid_model_without_a_price_leaves_the_cost_unknown() {
        let db = Database::open_in_memory().unwrap();
        let flow_yaml = LEAD.replace("gpt-4o-mini", "gpt-9-imaginary");
        let lead = db
            .create_agent(NewAgent {
                name: "Lead".into(),
                kind: AgentKind::Task,
                description: String::new(),
                flow_yaml,
            })
            .unwrap();
        let mut run = db.insert_run(&lead.id, lead.current_version, RunTrigger::Test).unwrap();
        let events = vec![json!({"type": "node_succeeded", "frame": "", "node_id": "assistant", "exec_id": "e1",
                                 "usage": {"prompt_tokens": 10, "completion_tokens": 10, "total_tokens": 20}})];
        let budget = run_budget(&db, &run, &events).unwrap();
        assert_eq!((budget.tokens_used, budget.estimated_cost_micros, budget.limit_reached), (20, None, false));
        assert_eq!((budget.priced_cost_micros, budget.unpriced_models), (0, vec!["gpt-9-imaginary".to_owned()]));

        run.status = RunStatus::Failed;
        run.error_message = Some("step limit exceeded".into());
        assert!(!run_budget(&db, &run, &[]).unwrap().limit_reached, "another limit is not the spending limit");
        run.error_message = Some("token budget of 20000 exceeded (20412 used)".into());
        assert!(run_budget(&db, &run, &[]).unwrap().limit_reached);
        let failed_run = vec![
            json!({"type": "node_started", "frame": "", "node_id": "assistant", "exec_id": "e1", "kind": "agent"}),
            json!({"type": "node_failed", "frame": "", "node_id": "assistant", "exec_id": "e1", "error_type": "limit_exceeded", "error": "step limit exceeded"}),
            json!({"type": "run_failed", "error": "step limit exceeded", "error_type": "limit_exceeded", "usage": {"prompt_tokens": 9000, "completion_tokens": 1000, "total_tokens": 10000}}),
        ];
        run.error_message = None;
        let budget = run_budget(&db, &run, &failed_run).unwrap();
        assert_eq!(
            (budget.tokens_used, budget.limit_reached),
            (10_000, false),
            "the run's total counts the failed step"
        );
        // The failed step's model has no price: never $0.00.
        assert_eq!(budget.estimated_cost_micros, None);
        assert_eq!(budget.unpriced_models, vec!["gpt-9-imaginary".to_owned()]);
    }

    /// DeepSeek bills per token and the app has no price for it: its run costs an unknown amount, never $0.
    /// Mixed with a priced model, the priced part stays apart from the whole.
    #[test]
    fn a_deepseek_step_has_an_unknown_cost_and_a_priced_step_beside_it_is_only_a_part() {
        let db = Database::open_in_memory().unwrap();
        let usage = json!({"prompt_tokens": 1000, "completion_tokens": 1000, "total_tokens": 2000});
        let deepseek_only =
            LEAD.replace("provider: openai, name: gpt-4o-mini", "provider: deepseek, name: deepseek-flash");
        let agent = db
            .create_agent(NewAgent {
                name: "DeepSeek".into(),
                kind: AgentKind::Task,
                description: String::new(),
                flow_yaml: deepseek_only,
            })
            .unwrap();
        let run = db.insert_run(&agent.id, agent.current_version, RunTrigger::Test).unwrap();
        let done =
            json!({"type": "node_succeeded", "frame": "", "node_id": "assistant", "exec_id": "e1", "usage": usage});
        let budget = run_budget(&db, &run, &[done]).unwrap();
        assert_eq!(budget.estimated_cost_micros, None, "not $0.00");
        assert_eq!((budget.priced_cost_micros, budget.unpriced_models.clone()), (0, vec!["deepseek-flash".to_owned()]));

        let mixed = LEAD
            .replace(
                "    - { id: end,",
                "    - { id: second, type: llm, model: { provider: azure-openai, name: my-gpt }, prompt_template: [] }\n    - { id: end,",
            );
        let agent = db
            .create_agent(NewAgent {
                name: "Mixed".into(),
                kind: AgentKind::Task,
                description: String::new(),
                flow_yaml: mixed,
            })
            .unwrap();
        let run = db.insert_run(&agent.id, agent.current_version, RunTrigger::Test).unwrap();
        let events = vec![
            json!({"type": "node_succeeded", "frame": "", "node_id": "assistant", "exec_id": "e1", "usage": usage}),
            json!({"type": "node_succeeded", "frame": "", "node_id": "second", "exec_id": "e2", "usage": usage}),
        ];
        let budget = run_budget(&db, &run, &events).unwrap();
        assert_eq!(budget.estimated_cost_micros, None, "the known part is not the whole cost");
        assert_eq!(budget.priced_cost_micros, 750, "gpt-4o-mini's part");
        assert_eq!(budget.unpriced_models, vec!["my-gpt".to_owned()]);
        let json = serde_json::to_value(&budget).unwrap();
        assert_eq!(json["pricedCostMicros"], 750);
        assert_eq!(json["unpricedModels"], json!(["my-gpt"]));
    }

    /// A model step that failed (stopped at a token limit, or after it used tokens) reports its
    /// tokens only in the run's total: they are priced at its model, or make the cost unknown.
    #[test]
    fn a_failed_model_step_is_counted_from_the_runs_total() {
        let db = Database::open_in_memory().unwrap();
        let agent_on = |flow_yaml: String| {
            db.create_agent(NewAgent {
                name: "Lead".into(),
                kind: AgentKind::Task,
                description: String::new(),
                flow_yaml,
            })
            .unwrap()
        };
        let started =
            json!({"type": "node_started", "frame": "", "node_id": "assistant", "exec_id": "e1", "kind": "agent"});
        let usage = json!({"prompt_tokens": 1000, "completion_tokens": 1000, "total_tokens": 2000});
        // What graphrt writes when the token limit stops the run: no `node_failed`, the tokens only
        // in the run's total.
        let stopped = vec![
            started.clone(),
            json!({"type": "run_failed", "error": "token budget of 1500 exceeded (2000 used)", "error_type": "limit_exceeded",
                   "usage": usage}),
        ];
        let priced = agent_on(LEAD.into());
        let run = db.insert_run(&priced.id, priced.current_version, RunTrigger::Test).unwrap();
        let budget = run_budget(&db, &run, &stopped).unwrap();
        assert_eq!((budget.tokens_used, budget.estimated_cost_micros), (2_000, Some(750)), "gpt-4o-mini's price");

        let deepseek =
            agent_on(LEAD.replace("provider: openai, name: gpt-4o-mini", "provider: deepseek, name: deepseek-flash"));
        let run = db.insert_run(&deepseek.id, deepseek.current_version, RunTrigger::Test).unwrap();
        let budget = run_budget(&db, &run, &stopped).unwrap();
        assert_eq!(budget.estimated_cost_micros, None, "not $0.00");
        assert_eq!(budget.unpriced_models, vec!["deepseek-flash".to_owned()]);

        // A step that fails by itself (a provider error after some turns) does write `node_failed`.
        let failed = vec![
            started.clone(),
            json!({"type": "node_failed", "frame": "", "node_id": "assistant", "exec_id": "e1", "error_type": "model_server",
                   "error": "server error (503): overloaded"}),
            json!({"type": "run_failed", "error": "model_server: server error (503): overloaded", "error_type": "model_server",
                   "usage": usage}),
        ];
        let failed_budget = run_budget(&db, &run, &failed).unwrap();
        assert_eq!((failed_budget.estimated_cost_micros, failed_budget.unpriced_models.len()), (None, 1));

        // A replay called no model: it cost nothing, whatever the recorded run's models cost.
        let replay = budget.clone().for_a_replay();
        assert_eq!(
            (replay.estimated_cost_micros, replay.unpriced_models.len(), replay.tokens_used),
            (Some(0), 0, 2_000)
        );

        // A step that failed before it used any token changes nothing.
        let early = vec![
            started.clone(),
            json!({"type": "node_failed", "frame": "", "node_id": "assistant", "exec_id": "e1",
                   "error_type": "price_missing", "error": "no price"}),
            json!({"type": "run_failed", "error": "no price", "error_type": "price_missing"}),
        ];
        assert_eq!(run_budget(&db, &run, &early).unwrap().estimated_cost_micros, Some(0));
    }

    /// Only a run that has ended has steps left over: a paused or running one has no total yet,
    /// and its open model step is not a cost nobody knows.
    #[test]
    fn a_paused_or_running_run_has_no_steps_left_over() {
        let db = Database::open_in_memory().unwrap();
        let flow_yaml = LEAD.replace("provider: openai, name: gpt-4o-mini", "provider: deepseek, name: deepseek-flash");
        let agent = db
            .create_agent(NewAgent {
                name: "Lead".into(),
                kind: AgentKind::Task,
                description: String::new(),
                flow_yaml,
            })
            .unwrap();
        let mut run = db.insert_run(&agent.id, agent.current_version, RunTrigger::Test).unwrap();
        let running = vec![
            json!({"type": "node_started", "frame": "", "node_id": "assistant", "exec_id": "e1", "kind": "agent"}),
            json!({"type": "node_progress", "frame": "", "node_id": "assistant", "exec_id": "e1", "name": "agent_step", "data": {}}),
        ];
        for status in [RunStatus::Running, RunStatus::Paused] {
            run.status = status;
            let budget = run_budget(&db, &run, &running).unwrap();
            assert_eq!((budget.estimated_cost_micros, budget.unpriced_models.len()), (Some(0), 0), "{status:?}");
        }
    }

    /// A step on a priced model whose calls a backup without a price answered: the backup is
    /// named, the cost is not known.
    #[test]
    fn a_left_over_step_counts_the_backup_that_answered() {
        let db = Database::open_in_memory().unwrap();
        let agent = db
            .create_agent(NewAgent {
                name: "Lead".into(),
                kind: AgentKind::Task,
                description: String::new(),
                flow_yaml: LEAD.into(),
            })
            .unwrap();
        let run = db.insert_run(&agent.id, agent.current_version, RunTrigger::Test).unwrap();
        let events = vec![
            json!({"type": "node_started", "frame": "", "node_id": "assistant", "exec_id": "e1", "kind": "agent"}),
            json!({"type": "node_progress", "frame": "", "node_id": "assistant", "exec_id": "e1", "name": "agent_step", "data": {}}),
            json!({"type": "node_progress", "frame": "", "node_id": "assistant", "exec_id": "e1", "name": "model_failover",
                   "data": {"provider": "deepseek", "model": "deepseek-flash",
                            "failed": [{"provider": "openai", "model": "gpt-4o-mini", "reason": "server error (503)"}]}}),
            json!({"type": "node_failed", "frame": "", "node_id": "assistant", "exec_id": "e1", "error_type": "timeout",
                   "error": "step timed out"}),
            json!({"type": "run_failed", "error": "step timed out", "error_type": "timeout",
                   "usage": {"prompt_tokens": 1000, "completion_tokens": 1000, "total_tokens": 2000}}),
        ];
        let budget = run_budget(&db, &run, &events).unwrap();
        assert_eq!(budget.estimated_cost_micros, None, "not gpt-4o-mini's price as the whole cost");
        assert_eq!(budget.unpriced_models, vec!["deepseek-flash".to_owned()]);
    }

    fn credit_agent(db: &Database, model: &str) -> crate::storage::models::Agent {
        db.create_agent(NewAgent {
            name: "Credit".into(),
            kind: AgentKind::Task,
            description: String::new(),
            flow_yaml: LEAD
                .replace("provider: openai, name: gpt-4o-mini", &format!("provider: graphrt, name: {model}")),
        })
        .unwrap()
    }

    fn one_step(prompt_tokens: u64, completion_tokens: u64) -> Vec<Json> {
        vec![json!({"type": "node_succeeded", "frame": "", "node_id": "assistant", "exec_id": "e1",
                    "usage": {"prompt_tokens": prompt_tokens, "completion_tokens": completion_tokens,
                              "total_tokens": prompt_tokens + completion_tokens}})]
    }

    /// A step on Graphrt Credit costs the router's price this process was given (a run asks before it
    /// starts), and has an unknown cost, not 0, when the process never asked for it (an older run after
    /// a restart).
    #[test]
    fn a_graphrt_credit_step_is_priced_by_the_router_or_has_an_unknown_cost() {
        let db = Database::open_in_memory().unwrap();
        let priced = credit_agent(&db, "test-only-summary-priced");
        crate::engine::prices::remember_router_prices(&[("test-only-summary-priced".to_owned(), 0.30, 2.50)]);
        let run = db.insert_run(&priced.id, priced.current_version, RunTrigger::Test).unwrap();
        let budget = run_budget(&db, &run, &one_step(1_000, 1_000)).unwrap();
        // 1 000 in at 0.30 and 1 000 out at 2.50 dollars per million: 300 + 2 500 micro-dollars.
        assert_eq!((budget.tokens_used, budget.estimated_cost_micros), (2_000, Some(2_800)));

        let never_asked = credit_agent(&db, "test-only-summary-never-asked");
        let run = db.insert_run(&never_asked.id, never_asked.current_version, RunTrigger::Test).unwrap();
        let budget = run_budget(&db, &run, &one_step(1_000, 1_000)).unwrap();
        assert_eq!((budget.tokens_used, budget.estimated_cost_micros), (2_000, None), "unknown, never 0");
    }

    /// Every way graphrt 2.1.1 words a stop at the run's budget, as it writes them, counts as the
    /// limit reached, on the run and on the failed step; its other limits do not.
    #[test]
    fn every_budget_stop_of_graphrt_is_the_limit_reached_and_its_other_limits_are_not() {
        let db = Database::open_in_memory().unwrap();
        let agent = credit_agent(&db, "test-only-summary-stops");
        let mut run = db.insert_run(&agent.id, agent.current_version, RunTrigger::Test).unwrap();
        run.status = RunStatus::Failed;
        let stops = [
            "token budget of 20000 exceeded (20412 used)",
            "cost budget of 1000 micro units exceeded (1689 used)",
            "the run's token or cost budget is spent",
            "the run's budget does not afford another call to `graphrt/gemini-3.5-flash-lite`: its input is about \
             1200 tokens, and what is left buys 40 output tokens (64 needed for a call that offers tools)",
            "the run's budget does not afford another call to `anthropic/claude-sonnet-5-5`: what is left buys 900 \
             output tokens, and its extended thinking alone takes 1024",
            "the answer of `graphrt/gemini-3.5-flash-lite` was cut at the output the run's budget left, and cannot be \
             used cut short",
            "the run's cost budget does not afford another image: it costs 40000 micro units and 1200 are left",
            "the run's cost budget does not afford embedding with `text-embedding-3-small`: it costs about 30 micro \
             units and 12 are left",
        ];
        let other_limits = [
            "step limit exceeded",
            "container nesting depth limit of 8 exceeded",
            "nesting depth limit of 8 exceeded by child runs",
            "at most 32 child runs at once in one run (4 per level of `max_concurrency` x 8 levels of `max_depth`)",
        ];
        let failed_step = |error: &str| {
            vec![json!({"type": "node_failed", "frame": "", "node_id": "assistant", "exec_id": "e1",
                        "error_type": "limit_exceeded", "error": error})]
        };
        for stop in stops {
            run.error_message = Some(stop.to_owned());
            assert!(run_budget(&db, &run, &[]).unwrap().limit_reached, "run: {stop}");
            run.error_message = None;
            assert!(run_budget(&db, &run, &failed_step(stop)).unwrap().limit_reached, "step: {stop}");
        }
        for other in other_limits {
            run.error_message = Some(other.to_owned());
            assert!(!run_budget(&db, &run, &failed_step(other)).unwrap().limit_reached, "{other}");
        }
    }
}
