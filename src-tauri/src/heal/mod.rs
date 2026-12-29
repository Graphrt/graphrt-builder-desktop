//! Mending a failed run (graphrt-heal): a failed run that has a recording gets a proposed edit of
//! the agent's document, proved by replaying the edited agent against the recording of the failed
//! run and the recordings of earlier good runs. A person approves or refuses it; nothing is saved
//! before that, and nothing a proposal changes is a secret, a permission, a plugin, a tool, a model
//! or the structure of the agent (graphrt-heal's guard refuses those).
//!
//! The proof makes no model call (the recordings answer), except the one to a model that proposes
//! the edit: one to three requests to the default model, at most about 40 000 tokens in all.

pub mod case;
pub mod proposals;

use std::sync::Arc;

use graphrt_heal::{
    Blocker, Budget, CaseResult, Failure, HealError, Healed, Input, Outcome, Proposer, Role, Sample, Status, Verdict,
    Verifier, VerifyError,
};
use graphrt_record::{Kind, Recording};
use serde::Serialize;

use crate::engine::RunManager;
use crate::error::{AppError, AppResult};
use crate::recordings::instrument::RecordingPlan;
use crate::recordings::observe::Observation;
use crate::recordings::RecordingStore;
use crate::storage::models::Agent;
pub use case::{failure_of_run, Case};

/// Data samples sent to the model, at most this many, this long.
const MAX_SAMPLES: usize = 6;
const SAMPLE_BYTES: usize = 1500;
const SAMPLES_BYTES: usize = 6000;
/// Earlier good runs the proposal is also proved against.
pub const MAX_EARLIER_RUNS: usize = 2;
/// Kinds of steps that run for real while proving (what the edit changes must really run).
const RUN_FOR_REAL: [&str; 1] = ["code"];

/// One recorded run the proposal was proved against.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProvedAgainst {
    pub run_id: String,
    /// The run that failed (it now finishes) or an earlier good run (it still finishes).
    pub is_the_failed_run: bool,
}

/// The step that failed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FailedStep {
    pub step: String,
    pub message: String,
}

/// What the person is shown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum HealReport {
    /// The agent finishes against the recording of the run: nothing to mend (a failure that came
    /// and went, such as a service that was down).
    NothingToMend,
    /// The recording does not have the calls the agent asks for, so the failure cannot be played
    /// again here.
    CannotReplay { detail: String },
    /// No edit of the agent fixes this failure.
    NotMendable { failed: FailedStep, why: String },
    /// No proposal passed the recorded runs.
    GaveUp { failed: FailedStep, tried: usize, why: String },
    /// A proposal that finishes every recorded run. It waits for the person.
    Proposal {
        proposal_id: String,
        failed: FailedStep,
        cause: String,
        explanation: String,
        /// The change as a unified diff.
        diff: String,
        /// Steps the change touches.
        steps: Vec<String>,
        proved_against: Vec<ProvedAgainst>,
    },
}

fn failed_step(failure: &Failure) -> FailedStep {
    FailedStep { step: failure.node_id.clone(), message: first_line(&failure.message).to_owned() }
}

fn first_line(text: &str) -> &str {
    text.lines().next().unwrap_or(text)
}

fn clip_json(value: &serde_json::Value) -> serde_json::Value {
    use serde_json::Value;
    fn clip(value: &Value, depth: usize) -> Value {
        match value {
            Value::String(text) if text.chars().count() > 160 => {
                Value::String(format!("{}...", text.chars().take(160).collect::<String>()))
            }
            Value::Array(items) if depth < 6 => {
                Value::Array(items.iter().take(3).map(|item| clip(item, depth + 1)).collect())
            }
            Value::Object(map) if depth < 6 => {
                Value::Object(map.iter().take(40).map(|(key, item)| (key.clone(), clip(item, depth + 1))).collect())
            }
            other => other.clone(),
        }
    }
    let clipped = clip(value, 0);
    let text = clipped.to_string();
    if text.len() > SAMPLE_BYTES {
        Value::String(format!("{}...", text.chars().take(SAMPLE_BYTES).collect::<String>()))
    } else {
        clipped
    }
}

/// What earlier steps handed on, from the recording of the failed run: the model sees the shape of
/// the data the failed step got.
pub fn samples_of(recording: &Recording, failed_step: &str) -> Vec<Sample> {
    let mut samples: Vec<Sample> = recording
        .entries
        .iter()
        .filter(|entry| matches!(entry.kind, Kind::Node | Kind::Tool))
        .filter(|entry| entry.node.as_deref() != Some(failed_step) || entry.error.is_none())
        .filter_map(|entry| {
            let output = entry.output.as_ref()?;
            let data = output.get("outputs").unwrap_or(output);
            let node = entry.node.clone().unwrap_or_else(|| entry.target.clone());
            Some(Sample { node, data: clip_json(data).to_string() })
        })
        .collect();
    let skipped = samples.len().saturating_sub(MAX_SAMPLES);
    samples.drain(..skipped);
    let mut total = 0;
    samples.retain(|sample| {
        total += sample.data.len();
        total <= SAMPLES_BYTES
    });
    samples
}

/// How a replay of a recorded run went with the edited agent.
pub fn status_of(observation: &Observation) -> Status {
    if let Some(miss) = observation.misses.first() {
        return Status::Unproven { reason: first_line(miss).to_owned() };
    }
    if observation.paused {
        return Status::Unproven {
            reason: "the run waits for a person, so it cannot be followed to its end".to_owned(),
        };
    }
    if observation.succeeded {
        return Status::Passed;
    }
    let failure = observation.first_unhandled();
    Status::Failed {
        node: failure.map(|f| f.node_id.clone()).unwrap_or_default(),
        error: failure
            .map(|f| format!("{}: {}", f.kind, f.message))
            .or_else(|| observation.run_error.clone())
            .unwrap_or_else(|| "the run failed".to_owned()),
    }
}

/// Replays the cases with an edited workflow, in this app's engine.
pub struct ReplayVerifier<'a> {
    pub runs: &'a RunManager,
    pub store: &'a RecordingStore,
    pub agent: &'a Agent,
    pub cases: &'a [Case],
    pub secrets: Vec<String>,
}

impl ReplayVerifier<'_> {
    /// One case against `workflow`.
    pub async fn observe(&self, workflow: &str, case: &Case) -> AppResult<Observation> {
        let session = self.store.begin_replay(&case.run_id, self.secrets.clone())?;
        let plan = RecordingPlan::new(session).running_for_real(&RUN_FOR_REAL);
        self.runs.observe_flow(self.agent, workflow, case.inputs.clone(), case.files_chosen, &plan).await
    }
}

impl Verifier for ReplayVerifier<'_> {
    fn verify<'a>(&'a self, workflow: &'a str) -> futures::future::BoxFuture<'a, Result<Vec<CaseResult>, VerifyError>> {
        Box::pin(async move {
            let mut results = Vec::with_capacity(self.cases.len());
            for case in self.cases {
                // A document that does not even start (a bad edit) is a failed proof, not a broken healing.
                let status = match self.observe(workflow, case).await {
                    Ok(observation) => status_of(&observation),
                    Err(error) => Status::Failed { node: String::new(), error: error.to_string() },
                };
                results.push(CaseResult { case: case.run_id.clone(), role: case.role, status });
            }
            Ok(results)
        })
    }
}

/// What a healing needs.
pub struct Healing<'a> {
    pub runs: &'a RunManager,
    pub store: &'a RecordingStore,
    pub agent: &'a Agent,
    /// The agent's document of the version the failed run used.
    pub flow_yaml: &'a str,
    pub failed: Case,
    pub earlier: Vec<Case>,
    pub secrets: Vec<String>,
    pub failure_from_events: Option<Failure>,
}

/// The result of [`mend`], before it is stored for approval.
pub enum Mended {
    Report(HealReport),
    Healed { failed: FailedStep, healed: Box<Healed> },
}

/// Finds out if the failure comes back from the recording, and when an edit can fix it asks
/// `proposer` for one until it is proved or the limits are used up.
///
/// # Errors
/// `Model` when the proposer fails, `Internal` for a recording that cannot be read.
pub async fn mend(healing: Healing<'_>, proposer: &dyn Proposer, budget: Budget) -> AppResult<Mended> {
    let verifier = ReplayVerifier {
        runs: healing.runs,
        store: healing.store,
        agent: healing.agent,
        cases: &[],
        secrets: healing.secrets.clone(),
    };
    // The failure must come back from the recording alone, else nothing proves a fix.
    let baseline = verifier.observe(healing.flow_yaml, &healing.failed).await?;
    if baseline.succeeded {
        return Ok(Mended::Report(HealReport::NothingToMend));
    }
    if let Some(miss) = baseline.misses.first() {
        return Ok(Mended::Report(HealReport::CannotReplay { detail: first_line(miss).to_owned() }));
    }
    let failure = match baseline.first_unhandled() {
        Some(step) => Failure {
            node_id: step.node_id.clone(),
            node_type: graphrt_heal::guard::node_type_of(healing.flow_yaml, &step.node_id).unwrap_or_default(),
            kind: step.kind.clone(),
            message: step.message.clone(),
        },
        None => healing
            .failure_from_events
            .clone()
            .ok_or_else(|| AppError::Internal("the run failed but no step reports the failure".into()))?,
    };
    let recording = healing.store.load(&healing.failed.run_id)?;
    let samples = samples_of(&recording, &failure.node_id);
    if let Verdict::NotHealable(blocker) = graphrt_heal::classify(&failure) {
        return Ok(Mended::Report(not_mendable(&failure, blocker)));
    }
    let mut cases = vec![healing.failed.clone()];
    cases.extend(healing.earlier.iter().cloned());
    let verifier = ReplayVerifier { cases: &cases, ..verifier };
    let input = Input {
        path: "agent.yaml".to_owned(),
        workflow: healing.flow_yaml.to_owned(),
        failure: failure.clone(),
        samples,
    };
    let outcome = graphrt_heal::heal(&input, proposer, &verifier, budget).await.map_err(|error| match error {
        HealError::Propose(error) => AppError::Model(error.to_string()),
        HealError::Verify(error) => AppError::Internal(error.to_string()),
    })?;
    Ok(match outcome {
        Outcome::NotHealable(blocker) => Mended::Report(not_mendable(&failure, blocker)),
        Outcome::GaveUp { rejected, stopped, .. } => {
            Mended::Report(HealReport::GaveUp { failed: failed_step(&failure), tried: rejected.len(), why: stopped })
        }
        Outcome::Healed(healed) => Mended::Healed { failed: failed_step(&failure), healed },
    })
}

fn not_mendable(failure: &Failure, blocker: Blocker) -> HealReport {
    HealReport::NotMendable { failed: failed_step(failure), why: blocker.advice().to_owned() }
}

/// The default model, as the model that proposes edits.
///
/// # Errors
/// `MissingCredentials` when no model is connected.
pub fn proposer_for(
    runs: &RunManager,
    db: &crate::storage::Database,
    credentials: &crate::credentials::CredentialStore,
) -> AppResult<Arc<dyn Proposer>> {
    let choice = crate::credentials::working_default_model(credentials, db, crate::model_lifecycle::today())?;
    let registry = runs.chat_registry()?;
    let chat = registry.get(choice.provider.registry_name()).map_err(|error| AppError::Model(error.to_string()))?;
    let chat = crate::model_rules::AppRequestModel::around(choice.provider.registry_name(), chat);
    let text_model = graphrt_llm::text_model::ChatTextModel::new(chat, choice.name);
    Ok(Arc::new(graphrt_heal::ModelProposer::new(Arc::new(text_model))))
}

/// The roles of the cases, for reports.
pub fn role_name(role: Role) -> &'static str {
    match role {
        Role::Failed => "failed",
        Role::Previous => "earlier",
    }
}

#[cfg(test)]
mod tests;
