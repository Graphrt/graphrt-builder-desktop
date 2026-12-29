//! "Test run": the agent is run once on example input before the person tries it, and the
//! result is shown in the builder chat as a preview card.
//!
//! - **Input.** The example input comes from the source the person named for the data (an API,
//!   WhatsApp, email... see [`super::data_source`]); until that source is connected, a fixture
//!   stands in ([`fixture`]).
//! - **Cost.** The default is [`Mode::Fixture`]: the model steps run on a fixture model, the reads
//!   from outside are sample data, so nothing is called and nothing costs. [`Mode::Real`] (the
//!   person's click on "Run with real data") uses the real reads and models; the number of model
//!   calls it made is in the report.
//! - **No side effect.** Whatever sends (a message, an email, a write to an API) is only
//!   previewed, in both modes: the report says what would have been sent ([`rewrite`]).
//! - **Auto-fix.** When a step fails, the builder is asked to fix it, at most [`MAX_FIXES`] times,
//!   each time followed by a new test. When it still fails the result is shown as it is.
//!
//! The document that runs is made from the agent's own ([`rewrite::plan`]); the engine that runs
//! it is the app's ([`runner`]); [`report_of`] turns what happened into the card.

pub(in crate::agent_builder) mod fixture;
pub(super) mod rewrite;
pub(super) mod runner;
#[cfg(test)]
mod tests;

use std::future::Future;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use super::data_source::{self, Kind, Source};
use super::language::{self, Language};
use super::{BuildProgress, BuildStage};
use crate::credentials::CredentialStore;
use crate::error::AppResult;
use crate::storage::models::{Agent, BuilderMessageRole};
use crate::storage::Database;

pub use rewrite::Mode;
use rewrite::{Plan, Role};
use runner::{Ended, Execution};

/// Most times the builder is asked to fix a failing test.
pub const MAX_FIXES: u8 = 2;

/// Longest result field the card carries, in characters.
const MAX_FIELD_CHARS: usize = 4000;

/// How the test ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// Every step that had to run did.
    Passed,
    /// A step failed.
    Failed,
    /// An agent step stopped to ask for approval to use a tool; nothing was done.
    Paused,
    /// The test could not start (a plugin or a key is missing, no example file).
    NotRun,
}

/// What happened to a step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepState {
    Ran,
    /// Ran on sample data or the fixture model.
    Fixture,
    /// Would send something; only previewed.
    DryRun,
    /// An approval step that went on without asking.
    ApprovalSkipped,
    Failed,
    /// Not reached because an earlier step failed.
    NotReached,
    /// The run finished without it (another branch was taken).
    NotUsed,
}

/// One step of the agent in the card.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StepReport {
    pub id: String,
    pub title: String,
    pub state: StepState,
    /// Why it failed, for a failed step.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// One thing the agent produced.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutputField {
    pub name: String,
    pub text: String,
}

/// What a step would have sent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WouldSend {
    pub step_id: String,
    pub title: String,
    pub preview: String,
}

/// Model calls of a test, so the cost is visible.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelCalls {
    /// Calls the agent's own steps made to a real model (always 0 on fixtures).
    pub agent: u32,
    /// Calls the builder made to fix the agent (at least one per fix).
    pub builder: u32,
}

/// The result of a test run, shown as a card in the builder chat.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TestRunReport {
    pub mode: Mode,
    pub status: Status,
    /// The source the example input stands for ("WhatsApp"), when the person named one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input_source: Option<String>,
    pub output: Vec<OutputField>,
    pub steps: Vec<StepReport>,
    pub would_send: Vec<WouldSend>,
    /// Why it failed or did not run, in plain words.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// How many times the builder fixed the agent during this test.
    pub fix_attempts: u8,
    /// What each fix changed, in the builder's words.
    pub fixes: Vec<String>,
    pub model_calls: ModelCalls,
    /// The agent's version that was tested last.
    pub agent_version: i64,
}

/// The source the person named for the agent's data: in the job itself, or in an answer to the
/// builder's question about it.
fn source_kind(db: &Database, agent: &Agent) -> Option<Kind> {
    if let Source::Named(kind) = data_source::detect(&agent.description, false) {
        return Some(kind);
    }
    db.list_builder_messages(&agent.id)
        .ok()?
        .into_iter()
        .rev()
        .filter(|message| message.role == BuilderMessageRole::User)
        .find_map(|message| match data_source::answer(&message.text) {
            Source::Named(kind) => Some(kind),
            _ => None,
        })
}

fn kind_label(kind: Kind) -> &'static str {
    match kind {
        Kind::File => "file",
        Kind::Email => "email",
        Kind::Api => "API",
        Kind::Spreadsheet => "spreadsheet",
        Kind::Whatsapp => "WhatsApp",
    }
}

fn text_of(value: &Json) -> String {
    let text = match value {
        Json::String(text) => text.clone(),
        Json::Null => String::new(),
        other => serde_json::to_string_pretty(other).unwrap_or_else(|_| other.to_string()),
    };
    text.chars().take(MAX_FIELD_CHARS).collect()
}

/// The card for what `execution` gave on `plan`.
fn report_of(
    plan: &Plan,
    execution: &Execution,
    mode: Mode,
    source: Option<Kind>,
    language: Language,
) -> TestRunReport {
    let failed_id = match &execution.ended {
        Ended::Failed { id, .. } => Some(id.as_str()),
        _ => None,
    };
    let run_ended_well = matches!(execution.ended, Ended::Succeeded);
    let steps = plan
        .steps
        .iter()
        .map(|step| {
            let finished = execution.succeeded.contains(&step.id);
            // A source taken out of the document never runs; its sample stands in for it.
            let replaced_by_sample = step.replaced;
            let state = if failed_id == Some(step.id.as_str()) {
                StepState::Failed
            } else if finished || (replaced_by_sample && !matches!(execution.ended, Ended::NotRun(_))) {
                match step.role {
                    Role::Real => StepState::Ran,
                    Role::Fixture => StepState::Fixture,
                    Role::DryRun => StepState::DryRun,
                    Role::Approval => StepState::ApprovalSkipped,
                }
            } else if run_ended_well {
                StepState::NotUsed
            } else {
                StepState::NotReached
            };
            let note = (state == StepState::Failed).then(|| match &execution.ended {
                Ended::Failed { error, .. } => error.clone(),
                _ => String::new(),
            });
            StepReport { id: step.id.clone(), title: step.title.clone(), state, note }
        })
        .collect();
    let would_send = plan
        .steps
        .iter()
        .filter(|step| step.role == Role::DryRun)
        .filter_map(|step| {
            let given = execution.outputs.get(&step.id)?;
            Some(WouldSend {
                step_id: step.id.clone(),
                title: step.title.clone(),
                preview: text_of(given.get("output").unwrap_or(given)),
            })
        })
        .chain(execution.denied_calls.iter().map(|(step_id, call)| {
            WouldSend {
                step_id: step_id.clone(),
                title: plan
                    .steps
                    .iter()
                    .find(|step| &step.id == step_id)
                    .map_or_else(|| step_id.clone(), |step| step.title.clone()),
                preview: denied_preview(call, language),
            }
        }))
        .collect();
    let mut output: Vec<OutputField> = plan
        .end_ids
        .iter()
        .filter_map(|id| execution.outputs.get(id).and_then(Json::as_object))
        .flatten()
        .map(|(name, value)| OutputField { name: name.clone(), text: text_of(value) })
        .collect();
    if output.is_empty() {
        output = plan
            .steps
            .iter()
            .filter(|step| step.kind == "answer")
            .filter_map(|step| execution.outputs.get(&step.id)?.get("answer"))
            .map(|value| OutputField { name: "answer".to_owned(), text: text_of(value) })
            .collect();
    }
    let (status, error) = match &execution.ended {
        // A run that ended well with items that failed is not a passed test (item 378's uc07: five pages that did not load).
        Ended::Succeeded if !execution.partial.is_empty() => (
            Status::Failed,
            Some(super::partial_run::sentences(&execution.partial, language)).map(|said| capitalised(&said)),
        ),
        Ended::Succeeded => (Status::Passed, None),
        Ended::Failed { id, error } => {
            let title = plan.steps.iter().find(|step| &step.id == id).map_or(id.as_str(), |step| step.title.as_str());
            (Status::Failed, Some(failed_sentence(title, error, language)))
        }
        Ended::Paused(reason) => (Status::Paused, Some(reason.clone())),
        Ended::NotRun(reason) => (Status::NotRun, Some(reason.clone())),
    };
    TestRunReport {
        mode,
        status,
        input_source: source.map(|kind| kind_label(kind).to_owned()),
        output,
        steps,
        would_send,
        error,
        fix_attempts: 0,
        fixes: Vec::new(),
        model_calls: ModelCalls { agent: execution.model_calls, builder: 0 },
        agent_version: 0,
    }
}

/// What the card says of a tool call an agent step asked for and the test run said no to.
fn denied_preview(call: &str, language: Language) -> String {
    match language {
        Language::Indonesian => {
            format!("Akan memakai {call} (di uji coba dijawab tidak, jadi tidak ada yang dikirim atau diubah)")
        }
        _ => format!("Would use {call} (the test said no, so nothing was sent or changed)"),
    }
}

fn failed_sentence(title: &str, error: &str, language: Language) -> String {
    match language {
        Language::Indonesian => format!("Langkah \"{title}\" gagal: {error}"),
        _ => format!("The step \"{title}\" failed: {error}"),
    }
}

/// The request to the builder to fix a failing test.
fn fix_request(report: &TestRunReport, language: Language) -> String {
    let error = report.error.as_deref().unwrap_or_default();
    match language {
        Language::Indonesian => format!(
            "Uji coba agent ini gagal. {error} Perbaiki langkah itu supaya uji coba berhasil, tanpa mengubah hal lain."
        ),
        _ => format!(
            "The test run of this agent failed. {error} Fix that step so the test passes, and change nothing else."
        ),
    }
}

/// Whether the builder can do something about the failure: not when the step that failed reads
/// from outside on real data (a wrong key, a closed service), which no change of the agent fixes.
fn is_fixable(plan: &Plan, execution: &Execution, mode: Mode) -> bool {
    // The steps that failed: the one that stopped the run, or those whose items failed in a run that went on.
    let failed: Vec<&str> = match &execution.ended {
        Ended::Failed { id, .. } => vec![id.as_str()],
        Ended::Succeeded => {
            execution.partial.iter().flat_map(|found| found.failed_steps.iter().map(String::as_str)).collect()
        }
        _ => return false,
    };
    let reads_outside = |id: &str| {
        plan.steps.iter().any(|step| {
            step.id == id
                && step.role == Role::Real
                && (step.kind == "http-request" || step.kind == "tool" || step.kind.contains('.'))
        })
    };
    failed.iter().any(|id| !(mode == Mode::Real && reads_outside(id)))
}

/// `text` with its first letter in capitals ("langkah ..." to "Langkah ..."), for a sentence that starts a line.
fn capitalised(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

/// Runs the test, and while it fails in a step the builder can fix (at most [`MAX_FIXES`] times)
/// asks `fix` to change the agent and tests again.
///
/// `run` gives the report of one test and whether a fix could help; `fix` gives what the builder
/// changed, or `None` when it changed nothing (the test then stops as it is).
pub(super) async fn run_with_fixes<Run, RunFuture, Fix, FixFuture>(
    mut run: Run,
    mut fix: Fix,
    language: Language,
) -> TestRunReport
where
    Run: FnMut() -> RunFuture,
    RunFuture: Future<Output = (TestRunReport, bool)>,
    Fix: FnMut(String) -> FixFuture,
    FixFuture: Future<Output = Option<String>>,
{
    let (mut report, mut fixable) = run().await;
    let mut fixes: Vec<String> = Vec::new();
    let mut builder_calls = 0;
    let mut agent_calls = report.model_calls.agent;
    while report.status == Status::Failed && fixable && fixes.len() < usize::from(MAX_FIXES) {
        builder_calls += 1;
        let Some(summary) = fix(fix_request(&report, language)).await else { break };
        fixes.push(summary);
        (report, fixable) = run().await;
        agent_calls += report.model_calls.agent;
    }
    report.fix_attempts = u8::try_from(fixes.len()).unwrap_or(MAX_FIXES);
    report.fixes = fixes;
    report.model_calls = ModelCalls { agent: agent_calls, builder: builder_calls };
    report
}

/// Tests `agent_id` once as `mode` says, fixing it when a step fails.
///
/// # Errors
/// Storage errors when the agent cannot be read; a test that fails is a report, not an error.
pub async fn test_agent(
    db: &Database,
    credentials: &CredentialStore,
    agent_id: &str,
    mode: Mode,
    on_progress: &(dyn Fn(BuildProgress) + Send + Sync),
    data_dir: Option<&Path>,
) -> AppResult<TestRunReport> {
    let agent = db.get_agent(agent_id)?;
    let language = language::detect(&agent.description);
    let source = source_kind(db, &agent);
    // An agent that was asked a question before its build has no steps: nothing to run until it is answered.
    if super::ask_first::is_waiting(db, agent_id) {
        return Ok(not_run_report(mode, source, super::ask_first::waiting_reason(language)));
    }
    let example_paths = super::saved_files::load(db, agent_id)?.map(|saved| saved.paths).unwrap_or_default();
    let announce = |stage: BuildStage, message: &str| {
        on_progress(BuildProgress { stage, message: message.to_owned(), draft: None, credit: None, asks_first: None })
    };

    let run = || async {
        announce(
            BuildStage::Checking,
            match (mode, language) {
                (Mode::Fixture, Language::Indonesian) => "Mencoba agent dengan data contoh",
                (Mode::Fixture, _) => "Trying the agent on sample data",
                (Mode::Real, Language::Indonesian) => "Mencoba agent dengan data asli",
                (Mode::Real, _) => "Trying the agent on real data",
            },
        );
        let Ok(agent) = db.get_agent(agent_id) else {
            return (not_run_report(mode, source, "the agent could not be read"), false);
        };
        let trusted = db.trusted_lookup_hosts(agent_id).unwrap_or_else(|_| crate::flow::TrustedHosts::none());
        let plan = match rewrite::plan(&agent.flow_yaml, mode, &trusted, source) {
            Ok(plan) => plan,
            Err(reason) => return (not_run_report(mode, source, &reason), false),
        };
        let setup = runner::Setup {
            db,
            credentials,
            mode,
            trusted_hosts: &trusted,
            example_paths: &example_paths,
            agent_id: Some(agent_id),
            models: None,
            language,
        };
        let execution = runner::execute(&plan, &setup).await;
        let mut report = report_of(&plan, &execution, mode, source, language);
        report.agent_version = agent.current_version;
        (report, is_fixable(&plan, &execution, mode))
    };
    let fix = |request: String| async move {
        announce(
            BuildStage::Repairing,
            match language {
                Language::Indonesian => "Memperbaiki agent setelah uji coba",
                _ => "Fixing the agent after the test",
            },
        );
        let before = db.get_agent(agent_id).ok()?.current_version;
        // The app writes this request from the error of the run, which can quote a file, a column or a value: it is
        // matched on this computer, never sent to the plugin search.
        let origin = super::RequestOrigin::Generated;
        let revision =
            super::revise_agent_from_chat(db, credentials, agent_id, &request, origin, on_progress, data_dir)
                .await
                .ok()?;
        // An answer or a question back saves no version: nothing was fixed.
        (revision.agent.current_version != before).then_some(revision.summary)
    };
    let mut report = run_with_fixes(run, fix, language).await;
    if let Ok(agent) = db.get_agent(agent_id) {
        report.agent_version = agent.current_version;
    }
    Ok(report)
}

fn not_run_report(mode: Mode, source: Option<Kind>, reason: &str) -> TestRunReport {
    TestRunReport {
        mode,
        status: Status::NotRun,
        input_source: source.map(|kind| kind_label(kind).to_owned()),
        output: Vec::new(),
        steps: Vec::new(),
        would_send: Vec::new(),
        error: Some(reason.to_owned()),
        fix_attempts: 0,
        fixes: Vec::new(),
        model_calls: ModelCalls::default(),
        agent_version: 0,
    }
}
