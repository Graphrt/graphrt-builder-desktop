//! `graphrt savings`: which model steps a cheaper model serves just as well.
//!
//! 1. [`plan`]: the router names the cheaper models worth trying and what the test costs. Nothing
//!    runs and nothing is spent. Only model names and the size of each call are sent
//!    ([`super::outgoing::sizes_only`]).
//! 2. [`try_models`]: only after the person saw what is sent and to whom, and agreed, the recorded
//!    run is played again on each chosen model. Only the model being tried is called for real.
//!    Every other step, tool and service is played from the recording or does not run at all, and
//!    nothing is sent, saved or changed ([`crate::recordings::trial`]). A step the recording does
//!    not have (the model wrote something else, so a later step got another input), a step that
//!    waits for a person and a helper agent end the test of that model there. Then the router
//!    compares the answers the model gave up to that point with the recorded ones, with no model
//!    ([`super::outgoing::for_comparison`]).
//! 3. The person applies a switch with a button that changes the agent's document
//!    ([`crate::agent_graph::node_models`]), after confirming.
//!
//! A switch is a statement about the recorded run: it says "the answers were the same on that
//! run", not that every run will be.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use graphrt_record::{Kind, Recording};
use serde::Serialize;
use serde_json::{json, Value};

use std::collections::BTreeMap;

use super::outgoing::{candidate_for_comparison, for_comparison, model_calls, same_model, sizes_only};
use super::router::PriceSource;
use super::Rupiah;
use crate::agent_graph::node_models::{model_steps, with_models, ModelSwitch};
use crate::engine::RunManager;
use crate::error::{AppError, AppResult};
use crate::recordings::instrument::RecordingPlan;
use crate::recordings::observe::Observation;
use crate::recordings::trial::{StopWhy, TrialGuard};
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

/// How far the test of one model came.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TrialOutcome {
    /// The whole run, to its end.
    Finished,
    /// A step needed what the recording does not have: the model wrote something else or went
    /// another way, a step the recorded run did not reach, or a step a recording does not keep.
    /// The guard cannot tell which, so the result does not say.
    StoppedAtStep,
    /// A step waits for a person.
    Approval,
    /// A step asked a helper agent, which is not part of a recording.
    HelperAgent,
    /// A step would call another AI model than the one tried.
    OtherModel,
    /// A step wanted to save to the agent's memory.
    MemoryWrite,
    /// A step of any kind failed in the test (also one the agent handled itself), and the same
    /// step in the same frame (loop item) did not fail in the recorded run. Its answers are not
    /// compared.
    Failed,
    /// The test could not start. There are no answers.
    CouldNotStart,
    /// The run started and was stopped as a whole before its end (a limit of tokens, money, time
    /// or steps). Its answers are not compared.
    StoppedBeforeEnd,
}

/// The test of one model: where it stopped and whether its answers were compared.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelTrial {
    pub model: String,
    pub outcome: TrialOutcome,
    /// The title of the step where the test stopped, when it stopped at one.
    pub step: Option<String>,
    /// What went wrong, for [`TrialOutcome::Failed`], [`TrialOutcome::CouldNotStart`] and
    /// [`TrialOutcome::StoppedBeforeEnd`].
    pub message: Option<String>,
    /// For [`TrialOutcome::Failed`]: the failures of the recorded run are known and that step failed
    /// nowhere in it. `false` when its events are gone or the step failed there on another item.
    pub unlike_recorded_run: bool,
    /// The tried model answered at least one call before the test ended.
    pub answered: bool,
    /// The model answered at least one model step and did not fail, so its answers went to the
    /// comparison.
    pub compared: bool,
}

/// The advice after the test.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SavingsAdvice {
    pub run_id: String,
    pub provider: String,
    /// The models whose answers were compared.
    pub tried: Vec<String>,
    /// How far the test of each model came, in the order they were tried.
    pub models: Vec<ModelTrial>,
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
    models: Vec<ModelTrial>,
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
        models,
        steps,
        saves_per_run: idr(answer.get("saving_per_run")),
    }
}

/// How many model calls each step made, by the router's label of a call.
fn calls_per_step(recording: &Recording, model: Option<&str>) -> BTreeMap<String, usize> {
    let mut counts = BTreeMap::new();
    for call in model_calls(recording) {
        if model.is_none_or(|model| same_model(&call.model, model)) {
            *counts.entry(call.step()).or_insert(0) += 1;
        }
    }
    counts
}

/// A switch is only kept for a step the model tried answered exactly as often as the recorded run
/// did. The router already keeps a step with fewer calls as it is (`only N of M calls were tried`);
/// this holds on this side too, for a test that stopped half way, and also for more calls than
/// recorded (another round of a check, for example), which the router does not see as a difference.
pub fn keep_steps_not_fully_tried(advice: &mut SavingsAdvice, original: &Recording, tried: &[(String, Recording)]) {
    let recorded = calls_per_step(original, None);
    let answered: BTreeMap<&str, BTreeMap<String, usize>> =
        tried.iter().map(|(model, candidate)| (model.as_str(), calls_per_step(candidate, Some(model)))).collect();
    for step in advice.steps.iter_mut().filter(|step| step.switch) {
        let needed = recorded.get(&step.step).copied().unwrap_or(0);
        let given = step
            .to_model
            .as_deref()
            .and_then(|model| answered.iter().find(|(tried, _)| same_model(tried, model)))
            .and_then(|(_, counts)| counts.get(&step.step).copied())
            .unwrap_or(0);
        if needed == 0 || given != needed {
            advice.saves_per_run = advice.saves_per_run.saturating_sub(step.saves_per_run);
            step.switch = false;
            step.to_model = None;
            step.saves_per_run = 0;
        }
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
    /// The recorded run was started in the app, so it was the owner's (`sys.user_id`).
    pub as_person: bool,
    /// The failed steps of the recorded run, as (frame, step), handled ones too: a loop item is its
    /// own frame. `None` when its events are gone.
    pub recorded_failures: Option<Vec<(String, String)>>,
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
/// the agent's memory (the quality checks do the same). The guard of the test stops anything else
/// that would go out or be saved, helper agents included ([`crate::recordings::trial`]).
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

/// The failed steps of run `run_id` as (frame, step), from its stored events; `None` when the
/// run has no events any more.
pub fn recorded_failures(db: &crate::storage::Database, run_id: &str) -> Option<Vec<(String, String)>> {
    let events = db.list_run_events(run_id).ok().filter(|events| !events.is_empty())?;
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    Some(
        events
            .iter()
            .filter(|record| record.event["type"] == "node_failed")
            .map(|record| (text(&record.event["frame"]), text(&record.event["node_id"])))
            .collect(),
    )
}

/// How far the test of one model came.
struct HowFar {
    outcome: TrialOutcome,
    step: Option<String>,
    message: Option<String>,
    unlike_recorded_run: bool,
}

/// The first step that failed in the test and not in the recorded run. A failure is the run's own
/// only when the same step in the same frame (the same loop item) failed in the recorded run too,
/// whatever its error says: such an item gives nothing in both runs, and an error text can read
/// differently (a token taken out, a waiting time).
fn new_failure<'a>(
    observation: &'a Observation,
    recorded: Option<&[(String, String)]>,
) -> Option<&'a crate::recordings::observe::StepFailure> {
    let failed: std::collections::BTreeSet<(&str, &str)> =
        recorded.unwrap_or_default().iter().map(|(frame, step)| (frame.as_str(), step.as_str())).collect();
    observation.failures.iter().find(|failure| !failed.contains(&(failure.frame.as_str(), failure.node_id.as_str())))
}

/// How far the test of `model` came: a step that failed in the test and not in the recorded run
/// first (also one the agent handled itself: it came before any stop, as the stop aborts the run),
/// then where the guard stopped it, else how the run ended.
fn trial_of(
    model: &str,
    recorded_failures: Option<&[(String, String)]>,
    guard: &TrialGuard,
    outcome: &AppResult<Observation>,
    title: &dyn Fn(&str) -> String,
) -> HowFar {
    let known = recorded_failures.is_some();
    let observation = match outcome {
        Ok(observation) => observation,
        Err(error) => {
            return HowFar {
                outcome: TrialOutcome::CouldNotStart,
                step: None,
                message: Some(error.to_string()),
                unlike_recorded_run: false,
            };
        }
    };
    if let Some(failure) = new_failure(observation, recorded_failures) {
        log::info!("the test of {model} failed at {}: {}", failure.node_id, failure.message);
        // Said only when the step failed nowhere in the recorded run (no other loop item either).
        let failed_before = recorded_failures.unwrap_or_default().iter().any(|(_, step)| *step == failure.node_id);
        return HowFar {
            outcome: TrialOutcome::Failed,
            step: Some(title(&failure.node_id)),
            message: Some(failure.message.clone()),
            unlike_recorded_run: known && !failed_before,
        };
    }
    if let Some(stop) = guard.stopped() {
        let outcome = match stop.why {
            StopWhy::NotRecorded => TrialOutcome::StoppedAtStep,
            StopWhy::Approval => TrialOutcome::Approval,
            StopWhy::Helper => TrialOutcome::HelperAgent,
            StopWhy::OtherModel => TrialOutcome::OtherModel,
            StopWhy::MemoryWrite => TrialOutcome::MemoryWrite,
        };
        return HowFar { outcome, step: stop.step.as_deref().map(title), message: None, unlike_recorded_run: false };
    }
    let plain = |outcome, step| HowFar { outcome, step, message: None, unlike_recorded_run: false };
    if observation.succeeded {
        return plain(TrialOutcome::Finished, None);
    }
    if observation.paused {
        return plain(TrialOutcome::Approval, observation.paused_at.as_deref().map(title));
    }
    // The run was stopped as a whole (a limit of tokens, money, time or steps), with no step that
    // failed on its own.
    if let Some(error) = &observation.run_error {
        log::info!("the test of {model} stopped before the end: {error}");
        return HowFar {
            outcome: TrialOutcome::StoppedBeforeEnd,
            step: None,
            message: Some(error.clone()),
            unlike_recorded_run: false,
        };
    }
    // A step failed as in the recorded run and nothing else said why the run ended.
    let failure = observation.first_unhandled();
    HowFar {
        outcome: TrialOutcome::StoppedBeforeEnd,
        step: failure.map(|failure| title(&failure.node_id)),
        message: Some(failure.map_or_else(|| "the run did not finish".to_owned(), |failure| failure.message.clone())),
        unlike_recorded_run: false,
    }
}

/// The titles of the steps of `flow_yaml`, by node id.
fn step_titles(flow_yaml: &str) -> BTreeMap<String, String> {
    crate::flow::summarize_flow(flow_yaml)
        .map(|summary| summary.steps.into_iter().map(|step| (step.id, step.title)).collect())
        .unwrap_or_default()
}

/// Plays the recorded run on each of `models` (this makes real calls to that model, and spends
/// money) and asks the router which steps to move. Only the model being tried is called for real:
/// every other step, tool and service is played from the recording or not run, and a step the
/// recording does not have ends the test of that model there ([`crate::recordings::trial`]). The
/// model calls it finished up to that point are still compared. `consent` says the person saw what
/// is sent and to whom, and agreed; without it nothing runs and nothing is sent.
///
/// # Errors
/// `InvalidInput` without `consent`, when nothing was chosen or the workflow has no model step;
/// `NotFound` for a run without a recording; `Model` when the router cannot answer.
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
    let titles = step_titles(trial.flow_yaml);
    let title = |step: &str| titles.get(step).cloned().unwrap_or_else(|| step.to_owned());
    let scratch = Scratch::new()?;
    let mut tried = Vec::new();
    let mut reports = Vec::new();
    for (index, model) in models.iter().enumerate() {
        let switches: Vec<ModelSwitch> = steps
            .iter()
            .map(|step| ModelSwitch { node_id: step.clone(), provider: provider.clone(), model: model.clone() })
            .collect();
        let flow = trial_flow(trial.flow_yaml, &switches)?;
        let copy = scratch.file(index);
        let guard = TrialGuard::new(&provider, model);
        let outcome = match trial.store.begin_trial(trial.run_id, &copy, trial.secrets.clone()) {
            Ok(session) => {
                let plan = RecordingPlan::for_trial(session, Arc::clone(&guard)).as_person(trial.as_person);
                trial.runs.observe_flow(trial.agent, &flow, trial.inputs.clone(), trial.files_chosen, &plan).await
            }
            Err(error) => Err(error),
        };
        let how = trial_of(model, trial.recorded_failures.as_deref(), &guard, &outcome, &title);
        // The calls the model finished are compared, also when the test stopped half way, but not
        // when the run failed: an answer that made the agent fail is never advised.
        let candidate = match copy.is_file() {
            true => Some(Recording::parse(&read_file(&copy)?).map_err(|error| AppError::Internal(error.to_string()))?),
            false => None,
        };
        let calls_on =
            |recording: &Recording| model_calls(recording).iter().filter(|call| same_model(&call.model, model)).count();
        let answered = candidate.as_ref().is_some_and(|candidate| calls_on(candidate) > calls_on(&recording));
        let compared = answered
            && !matches!(
                how.outcome,
                TrialOutcome::Failed | TrialOutcome::CouldNotStart | TrialOutcome::StoppedBeforeEnd
            );
        if let (true, Some(candidate)) = (compared, candidate) {
            tried.push((model.clone(), candidate));
        }
        reports.push(ModelTrial {
            model: model.clone(),
            outcome: how.outcome,
            step: how.step,
            message: how.message,
            unlike_recorded_run: how.unlike_recorded_run,
            answered,
            compared,
        });
    }
    let names: Vec<String> = tried.iter().map(|(model, _)| model.clone()).collect();
    if tried.is_empty() {
        // No model answered a step: there is nothing to compare, and nothing is sent.
        return Ok(SavingsAdvice {
            run_id: trial.run_id.to_owned(),
            provider,
            tried: names,
            models: reports,
            steps: Vec::new(),
            saves_per_run: 0,
        });
    }
    let request = recommend_body(&recording, &tried, &trial.secrets);
    let answer = trial.prices.post("savings/recommend", &request).await?;
    let mut advice = read_advice(trial.run_id, &provider, names, reports, &answer);
    keep_steps_not_fully_tried(&mut advice, &recording, &tried);
    Ok(advice)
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
