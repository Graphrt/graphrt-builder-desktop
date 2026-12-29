//! `graphrt savings`: which model steps a cheaper model serves just as well.
//!
//! 1. [`plan`]: the router names the cheaper models worth trying and what the test costs. Nothing
//!    runs and nothing is spent. Only model names and the size of each call are sent
//!    ([`super::outgoing::sizes_only`]).
//! 2. [`try_models`]: only after the person saw what is sent and to whom, and agreed, the recorded
//!    run is played again on each chosen model. Calls the recording has with the same input are
//!    served from it, every other call is made for real: the model steps call the candidate, and
//!    a later step whose input changed because the candidate wrote something else (a plugin, a web
//!    request, a message) runs for real too. Then the router compares the answers with the recorded
//!    ones, with no model ([`super::outgoing::for_comparison`]).
//! 3. The person applies a switch with a button that changes the agent's document
//!    ([`crate::agent_graph::node_models`]), after confirming.
//!
//! A switch is a statement about the recorded run: it says "the answers were the same on that
//! run", not that every run will be.

use std::path::{Path, PathBuf};

use graphrt_record::{Kind, Recording};
use serde::Serialize;
use serde_json::{json, Value};

use super::outgoing::{candidate_for_comparison, for_comparison, model_calls, sizes_only};
use super::router::PriceSource;
use super::Rupiah;
use crate::agent_graph::node_models::{model_steps, with_models, ModelSwitch};
use crate::engine::RunManager;
use crate::error::{AppError, AppResult};
use crate::recordings::instrument::RecordingPlan;
use crate::recordings::RecordingStore;
use crate::storage::models::Agent;

/// The most the test may cost at the high end, in whole rupiah (the router's own default).
pub const DEFAULT_MAX_TEST_COST_IDR: u64 = 5000;
/// How many cheaper models are tried at most.
pub const DEFAULT_MAX_CANDIDATES: usize = 3;

/// A cheaper model the router would try.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    pub model: String,
    /// How many model calls of the recorded run it would answer.
    pub calls: u64,
    pub test_cost: Rupiah,
    /// What a run saves if its answers are as good, in whole rupiah.
    pub saves_per_run: u64,
    pub selected: bool,
    /// Why it is not tried, when it is not.
    pub skipped: Option<String>,
}

/// The plan, before anything is spent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SavingsPlan {
    pub run_id: String,
    /// The provider the candidates are reached through: the one of the recorded run.
    pub provider: String,
    pub model_calls: u64,
    /// What the recorded run cost.
    pub run_cost: Rupiah,
    /// What the test costs, at most `limit` at the high end.
    pub test_cost: Rupiah,
    pub limit: u64,
    pub candidates: Vec<Candidate>,
}

/// What the advice says about one step.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StepAdvice {
    pub step: String,
    pub from_model: String,
    /// The model to move the step to (only for a switch).
    pub to_model: Option<String>,
    pub switch: bool,
    /// The router's one sentence.
    pub summary: String,
    pub saves_per_run: u64,
}

/// The advice after the test.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SavingsAdvice {
    pub run_id: String,
    pub provider: String,
    pub tried: Vec<String>,
    /// Models that could not run the workflow, with the reason.
    pub left_out: Vec<String>,
    pub steps: Vec<StepAdvice>,
    pub saves_per_run: u64,
}

fn text(value: &Value, key: &str) -> String {
    value.get(key).and_then(Value::as_str).unwrap_or_default().to_owned()
}

fn idr(value: Option<&Value>) -> u64 {
    value.and_then(|v| v.get("idr")).and_then(Value::as_u64).unwrap_or(0)
}

/// The provider of the first model call of a recording: where the candidates are reached.
pub fn recorded_provider(recording: &Recording) -> Option<String> {
    recording.entries.iter().find(|entry| entry.kind == Kind::Model).map(|entry| entry.target.clone())
}

/// Asks the router for the plan. Nothing is spent.
///
/// # Errors
/// `InvalidInput` for a recording with no model call; `Model` when the router cannot answer.
pub async fn plan(
    prices: &dyn PriceSource,
    run_id: &str,
    recording_text: &str,
    max_test_cost_idr: u64,
    max_candidates: usize,
) -> AppResult<SavingsPlan> {
    let recording = Recording::parse(recording_text).map_err(|error| AppError::Internal(error.to_string()))?;
    let provider = recorded_provider(&recording).ok_or_else(|| {
        AppError::InvalidInput("this run called no model, so there is nothing to make cheaper".into())
    })?;
    let body = json!({
        "recording": sizes_only(&model_calls(&recording)),
        "max_test_cost_idr": max_test_cost_idr,
        "max_candidates": max_candidates,
    });
    let answer = prices.post("savings/plan", &body).await?;
    let candidates = answer
        .get("candidates")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|candidate| {
            let selected = candidate.get("selected").and_then(Value::as_bool).unwrap_or(false);
            Candidate {
                model: text(candidate, "model"),
                calls: candidate.get("calls").and_then(Value::as_u64).unwrap_or(0),
                test_cost: Rupiah::from_span(candidate.get("test_cost")),
                saves_per_run: idr(candidate.get("saving_per_run_if_equivalent")),
                selected,
                skipped: (!selected)
                    .then(|| candidate.get("skipped").and_then(Value::as_str).unwrap_or("not selected").to_owned()),
            }
        })
        .collect();
    Ok(SavingsPlan {
        run_id: run_id.to_owned(),
        provider,
        model_calls: answer.get("model_calls").and_then(Value::as_u64).unwrap_or(0),
        run_cost: Rupiah::from_span(answer.get("run_cost")),
        test_cost: Rupiah::from_span(answer.get("test_cost")),
        limit: answer.get("budget_idr").and_then(Value::as_u64).unwrap_or(max_test_cost_idr),
        candidates,
    })
}

/// The steps of an advice answer, to show.
pub fn read_advice(
    run_id: &str,
    provider: &str,
    tried: Vec<String>,
    left_out: Vec<String>,
    answer: &Value,
) -> SavingsAdvice {
    let steps = answer
        .get("nodes")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|node| {
            let switch = node.get("action").and_then(Value::as_str) == Some("switch");
            let to_model = node.pointer("/apply/node_model").and_then(Value::as_str).map(str::to_owned);
            StepAdvice {
                step: text(node, "node"),
                from_model: text(node, "original_model"),
                switch: switch && to_model.is_some(),
                to_model,
                summary: text(node, "summary"),
                saves_per_run: idr(node.get("saving_per_run")),
            }
        })
        .collect();
    SavingsAdvice {
        run_id: run_id.to_owned(),
        provider: provider.to_owned(),
        tried,
        left_out,
        steps,
        saves_per_run: idr(answer.get("saving_per_run")),
    }
}

/// A folder of its own for the candidate recordings, removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> AppResult<Self> {
        let dir = std::env::temp_dir().join(format!("graphrt-savings-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir)
            .map_err(|error| AppError::Internal(format!("could not make a folder for the test: {error}")))?;
        Ok(Self(dir))
    }

    fn file(&self, index: usize) -> PathBuf {
        self.0.join(format!("candidate-{index}.jsonl"))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if let Err(error) = std::fs::remove_dir_all(&self.0) {
            log::warn!("could not remove the folder of the savings test: {error}");
        }
    }
}

/// What a test needs.
pub struct Trial<'a> {
    pub prices: &'a dyn PriceSource,
    pub runs: &'a RunManager,
    pub store: &'a RecordingStore,
    pub agent: &'a Agent,
    pub flow_yaml: &'a str,
    pub run_id: &'a str,
    pub inputs: Value,
    /// The paths of its file inputs are files the user chose (see `engine::files_were_chosen`).
    pub files_chosen: bool,
    pub secrets: Vec<String>,
}

fn read_file(path: &Path) -> AppResult<String> {
    std::fs::read_to_string(path)
        .map_err(|error| AppError::Internal(format!("could not read {}: {error}", path.display())))
}

/// The body of `POST /savings/recommend`: the original run and each candidate's calls on its own
/// model, in the reduced form of [`super::outgoing`], with `secrets` taken out once more. No judge
/// is asked for: the router compares by fixed rules, and steps it cannot decide stay as they are.
pub fn recommend_body(original: &Recording, tried: &[(String, Recording)], secrets: &[String]) -> Value {
    let candidates: Vec<Value> = tried
        .iter()
        .map(|(model, candidate)| {
            json!({"model": model, "recording": candidate_for_comparison(&model_calls(candidate), model, secrets)})
        })
        .collect();
    json!({"original": for_comparison(&model_calls(original), secrets), "candidates": candidates})
}

/// The agent as the test runs it: every model step on the candidate, without the backup models
/// of a step (they could reach a provider the question does not name) and without saving notes to
/// the agent's memory (the quality checks do the same). Helper agents are not covered: they run with their own
/// document and can still save notes to their own memory, as the question and docs/privacy.md say.
///
/// # Errors
/// `Workflow` when the document cannot be read or written.
pub fn trial_flow(flow_yaml: &str, switches: &[ModelSwitch]) -> AppResult<String> {
    let switched = with_models(flow_yaml, switches)?;
    let (without_backups, _) = crate::model_fallbacks::keep_fallbacks(&switched, &|_| false)?;
    crate::agent_graph::abilities::without_memory_writes(&without_backups)
}

/// The refusal of a test the person did not agree to.
pub fn without_consent() -> AppError {
    AppError::InvalidInput(
        "trying cheaper models runs the agent again and sends its answers to the Graphrt router: agree to it first"
            .into(),
    )
}

/// Plays the recorded run on each of `models` (this makes real model calls and spends money) and
/// asks the router which steps to move. `consent` says the person saw what is sent and to whom,
/// and agreed; without it nothing runs and nothing is sent.
///
/// # Errors
/// `InvalidInput` without `consent`, when nothing was chosen or the workflow has no model step;
/// `NotFound` for a run without a recording; `Model` when the router cannot answer or no model
/// could run the workflow.
pub async fn try_models(trial: Trial<'_>, models: &[String], consent: bool) -> AppResult<SavingsAdvice> {
    if !consent {
        return Err(without_consent());
    }
    if models.is_empty() {
        return Err(AppError::InvalidInput("choose at least one model to try".into()));
    }
    let original = std::fs::read_to_string(trial.store.file_for(trial.run_id)?)
        .map_err(|_| AppError::NotFound(format!("a recording of run {}", trial.run_id)))?;
    let recording = Recording::parse(&original).map_err(|error| AppError::Internal(error.to_string()))?;
    let provider = recorded_provider(&recording).ok_or_else(|| {
        AppError::InvalidInput("this run called no model, so there is nothing to make cheaper".into())
    })?;
    let steps: Vec<String> = model_steps(trial.flow_yaml)?.into_iter().map(|step| step.id).collect();
    if steps.is_empty() {
        return Err(AppError::InvalidInput("this agent has no step that calls a model".into()));
    }
    let scratch = Scratch::new()?;
    let mut tried = Vec::new();
    let mut left_out = Vec::new();
    for (index, model) in models.iter().enumerate() {
        let switches: Vec<ModelSwitch> = steps
            .iter()
            .map(|step| ModelSwitch { node_id: step.clone(), provider: provider.clone(), model: model.clone() })
            .collect();
        let flow = trial_flow(trial.flow_yaml, &switches)?;
        let copy = scratch.file(index);
        let outcome = match trial.store.begin_trial(trial.run_id, &copy, trial.secrets.clone()) {
            Ok(session) => {
                trial
                    .runs
                    .observe_flow(
                        trial.agent,
                        &flow,
                        trial.inputs.clone(),
                        trial.files_chosen,
                        &RecordingPlan::new(session),
                    )
                    .await
            }
            Err(error) => Err(error),
        };
        match outcome {
            Ok(observation) if observation.succeeded => {
                let text = read_file(&copy)?;
                let candidate = Recording::parse(&text).map_err(|error| AppError::Internal(error.to_string()))?;
                tried.push((model.clone(), candidate));
            }
            Ok(observation) => {
                let why = observation
                    .first_unhandled()
                    .map(|failure| failure.message.clone())
                    .or(observation.run_error)
                    .unwrap_or_else(|| "the run did not finish".to_owned());
                left_out.push(format!("{model}: {why}"));
            }
            Err(error) => left_out.push(format!("{model}: {error}")),
        }
    }
    if tried.is_empty() {
        return Err(AppError::Model(format!(
            "no cheaper model could run this agent, so there is nothing to compare ({})",
            left_out.join("; ")
        )));
    }
    let names: Vec<String> = tried.iter().map(|(model, _)| model.clone()).collect();
    let request = recommend_body(&recording, &tried, &trial.secrets);
    let answer = trial.prices.post("savings/recommend", &request).await?;
    Ok(read_advice(trial.run_id, &provider, names, left_out, &answer))
}

/// The switches to save for the steps of `advice` the person chose.
///
/// # Errors
/// `InvalidInput` for a step the advice does not say to switch.
pub fn switches_for(advice: &SavingsAdvice, chosen_steps: &[String]) -> AppResult<Vec<ModelSwitch>> {
    chosen_steps
        .iter()
        .map(|step| {
            let advised = advice.steps.iter().find(|advised| advised.step == *step && advised.switch);
            let model = advised.and_then(|advised| advised.to_model.clone());
            model
                .map(|model| ModelSwitch { node_id: step.clone(), provider: advice.provider.clone(), model })
                .ok_or_else(|| AppError::InvalidInput(format!("the advice does not say to move the step {step}")))
        })
        .collect()
}
