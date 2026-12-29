//! Build from examples: the person gives an example input and the result they want, the builder
//! makes the agent, runs it on the input, compares what it made with the example result and
//! improves it until it matches (or the limits are reached).
//!
//! - [`facts`]: what is checked in a file or an output: figures, columns, sections, JSON keys.
//! - [`score`]: the comparison, without a model, and what does not match yet in plain words.
//! - [`refine`]: the loop and its limits (fixes, model calls).
//! - [`store`]: the example kept with the agent, a folder the `graphrt` CLI can run again.
//! - [`suite`]: the `graphrt eval` file made from the example.
//!
//! The model is only used for what it is needed for: the builder's own fixes and the agent's own
//! steps. Nothing here asks a model whether a result "looks right"; figures and structure are
//! checked by program, and style is left to the person.
//!
//! Only the person's example reaches the checks. Where the data really comes from (an API, WhatsApp,
//! an email and which provider) is still asked, never taken from the example.

pub mod facts;
pub mod refine;
pub mod score;
pub mod store;
pub mod suite;

use std::path::Path;

use super::language::{self, Language};
use super::test_run::{rewrite, runner};
use super::{BuildProgress, BuildStage};
use crate::credentials::CredentialStore;
use crate::error::{AppError, AppResult};
use crate::flow::TrustedHosts;
use crate::storage::Database;
use facts::Facts;
use refine::{Fixed, Limits, Outcome, RunResult, Stop};

/// The end of a build from examples, for the screen.
#[derive(Debug, Clone, PartialEq)]
pub struct ExamplesResult {
    pub passed: bool,
    pub percent: u32,
    /// What the builder tells the person, in the language of their request.
    pub summary: String,
    /// Model calls the agent's own runs made, and the builder's calls (fixes).
    pub run_calls: u32,
    pub builder_calls: u32,
    /// The folder with the example and the test the CLI runs.
    pub folder: std::path::PathBuf,
}

/// The note for the builder's request: the structure of the result the person wants (its columns
/// and sections, and how many figures it states), never its values.
///
/// # Errors
/// `InvalidInput` for a file that cannot be read.
pub(super) async fn request_note(paths: &[String]) -> AppResult<Option<String>> {
    if paths.is_empty() {
        return Ok(None);
    }
    let mut note = String::from(
        "The person gave an example of the result they want (structure only). The agent must make a result with \
         these columns, sections and fields, with every figure worked out from the input data:",
    );
    for path in paths {
        let facts = Facts::read(Path::new(path.trim())).await?;
        note.push_str(&format!("\n- {}: ", facts.name));
        let mut parts = Vec::new();
        for table in &facts.tables {
            let sheet = table.sheet.as_deref().map(|sheet| format!("sheet \"{sheet}\", ")).unwrap_or_default();
            parts.push(format!("{sheet}columns {}", table.columns.join(", ")));
        }
        if !facts.sections.is_empty() && facts.tables.is_empty() {
            parts.push(format!("sections {}", facts.sections.join(", ")));
        }
        if !facts.keys.is_empty() {
            parts.push(format!("fields {}", facts.keys.join(", ")));
        }
        parts.push(format!("{} figures", suite::figures_of(&facts).len()));
        note.push_str(&parts.join("; "));
    }
    Ok(Some(note))
}

fn progress(on_progress: &(dyn Fn(BuildProgress) + Send + Sync), stage: BuildStage, message: &str) {
    on_progress(BuildProgress { stage, message: message.to_owned(), draft: None, credit: None, asks_first: None });
}

/// Facts of what a run made: the values of its end steps, then the files it wrote.
async fn produced_of(plan: &rewrite::Plan, execution: &runner::Execution) -> Vec<Facts> {
    let mut produced = Vec::new();
    for id in &plan.end_ids {
        if let Some(serde_json::Value::Object(outputs)) = execution.outputs.get(id) {
            produced.extend(outputs.iter().map(|(name, value)| Facts::from_value(name, value)));
        }
    }
    for (name, bytes) in &execution.files {
        // A file that cannot be read stays out of the comparison; the figures it held are then missing.
        match Facts::from_bytes(name, bytes.clone()).await {
            Ok(facts) => produced.push(facts),
            Err(error) => log::info!("the example check skips {name}: {error}"),
        }
    }
    produced
}

/// Runs the agent once on the example input, as the person's real run would, sends only previewed.
async fn run_once(
    db: &Database,
    credentials: &CredentialStore,
    agent_id: &str,
    input_paths: &[String],
    language: Language,
) -> RunResult {
    let not_run = |reason: String| RunResult { not_run: Some(reason), ..RunResult::default() };
    let Ok(agent) = db.get_agent(agent_id) else { return not_run("the agent could not be read".to_owned()) };
    let trusted = db.trusted_lookup_hosts(agent_id).unwrap_or_else(|_| TrustedHosts::none());
    let plan = match rewrite::plan(&agent.flow_yaml, rewrite::Mode::Real, &trusted, None) {
        Ok(plan) => plan,
        Err(reason) => return not_run(reason),
    };
    let setup = runner::Setup {
        db,
        credentials,
        mode: rewrite::Mode::Real,
        trusted_hosts: &trusted,
        example_paths: input_paths,
        agent_id: Some(agent_id),
        models: None,
        language,
    };
    let execution = runner::execute(&plan, &setup).await;
    match &execution.ended {
        runner::Ended::Succeeded => {}
        runner::Ended::Failed { id, error } => return not_run(format!("step `{id}` failed: {error}")),
        runner::Ended::Paused(reason) | runner::Ended::NotRun(reason) => return not_run(reason.clone()),
    }
    RunResult {
        produced: produced_of(&plan, &execution).await,
        model_calls: execution.model_calls,
        flow_yaml: agent.flow_yaml,
        not_run: None,
    }
}

/// What the builder says after the loop, in the person's language.
fn closing_words(outcome: &Outcome, language: Language) -> String {
    let id = language == Language::Indonesian;
    let fixes = outcome.fixes.len();
    let head = match (&outcome.stop, id) {
        (Stop::Matched, true) if fixes == 0 => "Hasil agent sudah cocok dengan contoh Anda.".to_owned(),
        (Stop::Matched, true) => format!("Hasil agent cocok dengan contoh Anda setelah {fixes} perbaikan."),
        (Stop::Matched, false) if fixes == 0 => "The agent's result already matches your example.".to_owned(),
        (Stop::Matched, false) => format!("The agent's result matches your example after {fixes} fix(es)."),
        (Stop::NotRun(reason), true) => format!("Agent belum bisa dicoba dengan contoh Anda: {reason}."),
        (Stop::NotRun(reason), false) => format!("The agent could not be tried on your example yet: {reason}."),
        (Stop::OutOfFixes, true) => {
            format!("Setelah {fixes} perbaikan, hasil agent belum sepenuhnya cocok dengan contoh.")
        }
        (Stop::OutOfFixes, false) => {
            format!("After {fixes} fix(es) the result still does not fully match the example.")
        }
        (Stop::OutOfBudget, true) => {
            "Saya berhenti karena batas pemakaian model untuk mencocokkan contoh sudah tercapai.".to_owned()
        }
        (Stop::OutOfBudget, false) => {
            "I stopped because the model use allowed for matching the example was reached.".to_owned()
        }
        (Stop::NoChange, true) => {
            "Saya belum menemukan perubahan yang membuat hasilnya lebih dekat ke contoh.".to_owned()
        }
        (Stop::NoChange, false) => "I could not find a change that brings the result closer to the example.".to_owned(),
        (Stop::Worse, true) => {
            "Perbaikan terakhir membuat hasil lebih jauh dari contoh, jadi saya kembali ke versi yang lebih baik."
                .to_owned()
        }
        (Stop::Worse, false) => "The last fix made the result worse, so I went back to the better version.".to_owned(),
    };
    if matches!(outcome.stop, Stop::Matched | Stop::NotRun(_)) {
        return head;
    }
    format!("{head}\n{}", outcome.report.summary(language))
}

/// Builds on the example: keeps it with the agent, runs the agent on the input, and improves it
/// until the result matches the example result or [`Limits`] are reached.
///
/// `input_files` are the example inputs the agent was built from; `expected_files` the results the
/// person wants. Recorded in the builder chat as one message.
///
/// # Errors
/// `InvalidInput` when a file of the example cannot be read or kept; a loop that ends without a
/// match is a result, not an error.
pub async fn match_examples(
    db: &Database,
    credentials: &CredentialStore,
    agent_id: &str,
    input_files: &[String],
    expected_files: &[String],
    on_progress: &(dyn Fn(BuildProgress) + Send + Sync),
    data_dir: &Path,
) -> AppResult<ExamplesResult> {
    let agent = db.get_agent(agent_id)?;
    let language = language::detect(&agent.description);
    let mut expected = Vec::new();
    for path in expected_files {
        expected.push(Facts::read(Path::new(path.trim())).await?);
    }
    if expected.is_empty() {
        return Err(AppError::InvalidInput("give the result you expect as an example".into()));
    }
    let trusted = db.trusted_lookup_hosts(agent_id).unwrap_or_else(|_| TrustedHosts::none());
    let file_inputs = rewrite::plan(&agent.flow_yaml, rewrite::Mode::Real, &trusted, None)
        .map(|plan| plan.file_inputs)
        .unwrap_or_default();
    let saved = store::save(data_dir, &agent, input_files, expected_files, &file_inputs, &expected)?;
    let input_copies: Vec<String> = saved.inputs.iter().map(|path| path.to_string_lossy().into_owned()).collect();

    let run = || {
        progress(
            on_progress,
            BuildStage::Checking,
            if language == Language::Indonesian {
                "Mencoba agent dengan contoh Anda"
            } else {
                "Trying the agent on your example"
            },
        );
        run_once(db, credentials, agent_id, &input_copies, language)
    };
    let fix = |request: String| async move {
        progress(
            on_progress,
            BuildStage::Repairing,
            if language == Language::Indonesian {
                "Mencocokkan hasil dengan contoh"
            } else {
                "Matching the result to the example"
            },
        );
        let before = db.get_agent(agent_id).ok()?.current_version;
        // The app writes this request from the example result (file names, columns, figures): it is matched on this
        // computer, never sent to the plugin search.
        let origin = super::RequestOrigin::Generated;
        let revision =
            super::revise_agent_from_chat(db, credentials, agent_id, &request, origin, on_progress, Some(data_dir))
                .await
                .ok()?;
        // An answer or a question back saves no version: nothing was fixed.
        (revision.agent.current_version != before)
            .then_some(Fixed { summary: revision.summary, previous_version: before })
    };
    let outcome = refine::refine(&expected, language, Limits::default(), run, fix).await;
    if let Some(version) = outcome.restore {
        db.restore_agent_version(agent_id, version)?;
    }
    let latest = db.get_agent(agent_id)?;
    if let Err(error) = store::write_workflow(&saved, &latest, &file_inputs, &expected) {
        log::warn!("could not update the example test of agent {agent_id}: {error}");
    }
    let summary = closing_words(&outcome, language);
    super::history::record_note(db, &latest, &summary);
    progress(on_progress, BuildStage::Done, &summary);
    Ok(ExamplesResult {
        passed: matches!(outcome.stop, Stop::Matched),
        percent: outcome.report.percent(),
        summary,
        run_calls: outcome.run_calls,
        builder_calls: outcome.builder_calls,
        folder: saved.folder,
    })
}

#[cfg(test)]
mod tests;
