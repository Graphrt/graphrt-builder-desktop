//! A trial run of the steps that need no model, on the person's example files, before the
//! builder says the agent is ready.
//!
//! A retest saw two drafts that passed every check and then failed at their first run with a
//! SQL error DuckDB reports only when it binds the query: `Ambiguous reference to column name
//! "DF"` (two tables with the same column, joined) and `Alias with name "Segment" exists, but
//! aliases cannot be used as part of an expression in the GROUP BY`. The checks before it read the
//! SQL and the column names; they cannot tell what DuckDB will say. The trial runs the steps that
//! need no model (reading the files, SQL, text and rule checks) on the example files with the same
//! plugins the agent runs with, and a SQL error goes back to the model as any other problem.
//!
//! It costs nothing (no model is called), changes nothing (a step that sends or saves is left out,
//! see [`subflow`]) and is bounded in time and size. It is skipped, with a sentence for the person,
//! when it cannot run: a plugin is not installed, a file is too large or none matches an input.
//! Only a SQL error that is the draft's own fault is a problem; anything about the computer
//! (a plugin not trusted, a file it may not read) is a skip, never a refusal.

mod subflow;

use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use futures::StreamExt;
use graphrt_core::{Event, IndexMap, RunInput, Value};
use serde_json::Value as Json;

use super::file_structure::ExampleFileInfo;
use super::language::Language;
use crate::credentials::CredentialStore;
use crate::engine::{prepare_engine_and_env, ModelRegistrySource, RunScope};
use crate::error::AppResult;
use crate::flow::TrustedHosts;
use crate::plugins::run_env::RunPluginEnv;
use crate::storage::Database;

/// Longest the trial may take, in all.
const TIME_LIMIT: Duration = Duration::from_secs(60);

/// Largest example file the trial reads (bigger ones are left to the real run).
const MAX_FILE_BYTES: u64 = 25 * 1024 * 1024;

/// Most characters of a database error the person or the model is shown.
const MAX_ERROR_CHARS: usize = 400;

/// What DuckDB's own words say when the SQL, not the data or the computer, is at fault.
const SQL_ERROR_MARKERS: &[&str] = &["Binder Error", "Catalog Error", "Parser Error", "Ambiguous reference"];

/// How the trial ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Outcome {
    /// The steps ran, or failed in a way that is not the draft's SQL.
    Passed,
    /// A SQL step failed; the message is for the model.
    Problem(String),
    /// Not tried; why, as a sentence for the person.
    Skipped(String),
}

/// Where the example files are on this computer: the paths of the build, or the references the
/// agent kept for its revisions (`saved_files`). An agent built before they were kept has none.
#[derive(Debug, Clone, Copy)]
pub(super) struct Samples<'a> {
    pub db: &'a Database,
    pub paths: &'a [String],
}

/// An engine that has no model: the trial never calls one.
#[derive(Debug)]
struct NoModels;

impl ModelRegistrySource for NoModels {
    fn build_registry(&self, _credentials: &CredentialStore, _db: &Database) -> AppResult<graphrt_llm::ModelRegistry> {
        Ok(graphrt_llm::ModelRegistry::new())
    }
}

/// Runs the model-free steps of `flow_yaml` on the example files at `samples.paths`.
/// `files` is their structure (to tell which file a `file` input stands for).
pub(super) async fn check(
    flow_yaml: &str,
    files: &[ExampleFileInfo],
    samples: Samples<'_>,
    language: Language,
) -> Outcome {
    let Some(subflow) = subflow::deterministic(flow_yaml) else { return Outcome::Passed };
    let inputs = match inputs_for(&subflow, flow_yaml, files, samples.paths) {
        Ok(inputs) => inputs,
        Err(reason) => return Outcome::Skipped(skipped_sentence(&reason, language)),
    };
    let mut outputs = StepOutputs::new();
    let ended = tokio::time::timeout(TIME_LIMIT, run_collecting(samples.db, &subflow, inputs, &mut outputs)).await;
    // What the steps gave before the run ended is compared with what the later steps read, also
    // when a step after them failed: a rule that cannot read its facts is how that looks.
    let read_problem = || outputs_problem(flow_yaml, &outputs).map_or(Outcome::Passed, Outcome::Problem);
    match ended {
        Err(_) => Outcome::Skipped(skipped_sentence("it took longer than a minute", language)),
        Ok(Ok(())) => read_problem(),
        Ok(Err(Failure::NotRun(reason))) => {
            log::info!("the trial run of the model-free steps could not start: {reason}");
            Outcome::Skipped(skipped_sentence(&short(&reason), language))
        }
        Ok(Err(Failure::Step { id, error })) => match step_failure(&subflow, &id, &error) {
            Outcome::Passed => read_problem(),
            other => other,
        },
    }
}

/// What the trial run gives each input: the path of the example file for a `file` input, a
/// sample for the others.
fn inputs_for(
    subflow: &subflow::Subflow,
    flow_yaml: &str,
    files: &[ExampleFileInfo],
    paths: &[String],
) -> Result<IndexMap<String, Value>, String> {
    if paths.is_empty() {
        return Err("no example file is attached to this agent".to_owned());
    }
    let nodes: Vec<Json> = serde_saphyr::from_str::<Json>(flow_yaml)
        .ok()
        .and_then(|document| document.pointer("/graph/nodes").and_then(Json::as_array).cloned())
        .unwrap_or_default();
    let by_name: HashMap<String, &String> = paths
        .iter()
        .filter_map(|path| Path::new(path.trim()).file_name().map(|name| (name.to_string_lossy().into_owned(), path)))
        .collect();
    let mut values = IndexMap::new();
    for input in &subflow.inputs {
        if !input.is_file {
            values.insert(input.name.clone(), Value::from_json(input.sample.clone()));
            continue;
        }
        let file = super::input_files::file_of_input(&nodes, &input.name, files)
            .ok_or_else(|| format!("it could not tell which example file `{}` stands for", input.label_or_name()))?;
        let path =
            by_name.get(&file.name).ok_or_else(|| format!("the example file {} is not on this computer", file.name))?;
        let Ok(metadata) = std::fs::metadata(path.trim()) else {
            return Err(format!("the example file {} is not on this computer", file.name));
        };
        if metadata.len() > MAX_FILE_BYTES {
            return Err(format!("{} is larger than {} MB", file.name, MAX_FILE_BYTES / (1024 * 1024)));
        }
        values.insert(input.name.clone(), Value::from(path.trim().to_owned()));
    }
    Ok(values)
}

impl subflow::StartInput {
    fn label_or_name(&self) -> &str {
        if self.label.is_empty() {
            &self.name
        } else {
            &self.label
        }
    }
}

/// Why the trial did not reach the end.
#[derive(Debug)]
enum Failure {
    /// The engine could not be built or started (a plugin is not installed, a file refused).
    NotRun(String),
    /// A step failed.
    Step { id: String, error: String },
}

/// What each step that ran gave, by step id: `{ "data": ..., ... }` as its output names.
type StepOutputs = HashMap<String, Json>;

#[cfg(test)]
async fn run(db: &Database, subflow: &subflow::Subflow, inputs: IndexMap<String, Value>) -> Result<(), Failure> {
    run_collecting(db, subflow, inputs, &mut StepOutputs::new()).await
}

/// Runs the trial; `outputs` gets what each step gave as it succeeds.
async fn run_collecting(
    db: &Database,
    subflow: &subflow::Subflow,
    mut inputs: IndexMap<String, Value>,
    outputs: &mut StepOutputs,
) -> Result<(), Failure> {
    // The agent's own folder, as a real run has it: the example files are copied to `uploads/`,
    // which is where the SQL step reads them, and the plugins read and save only below it.
    let workspace =
        tempfile::tempdir().map_err(|error| Failure::NotRun(format!("no room for a work folder ({error})")))?;
    let root = workspace.path().to_path_buf();
    let output = root.join(crate::agent_files::REPORTS_DIR);
    std::fs::create_dir_all(root.join("uploads"))
        .and_then(|()| std::fs::create_dir_all(&output))
        .map_err(|error| Failure::NotRun(format!("could not set up a work folder ({error})")))?;
    for input in subflow.inputs.iter().filter(|input| input.is_file) {
        let Some(Value::String(path)) = inputs.get(&input.name) else { continue };
        let source = Path::new(path.as_ref());
        let Some(name) = source.file_name() else { continue };
        std::fs::copy(source, root.join("uploads").join(name))
            .map_err(|error| Failure::NotRun(format!("could not copy an example file ({error})")))?;
    }
    let plugins = crate::agent_files::abilities::local_file_plugins(&subflow.yaml);
    let plugin_env = RunPluginEnv {
        project: Default::default(),
        defaults: crate::plugins::run_env::folder_defaults(&plugins, &root, &output),
    };
    let credentials = CredentialStore::in_memory();
    let trusted_hosts = TrustedHosts::none();
    let scope = RunScope { agent_id: None, trusted_hosts: &trusted_hosts, files: None, plugin_env: Some(&plugin_env) };
    let (engine, env) = prepare_engine_and_env(
        &subflow.yaml,
        &scope,
        &credentials,
        db,
        &NoModels,
        graphrt_core::tool::ToolRegistry::new(),
    )
    .map_err(not_run)?;
    crate::engine::attach_chosen_files(&subflow.yaml, &mut inputs)
        .map_err(|error| Failure::NotRun(error.to_string()))?;
    let mut run_input = RunInput::new()
        .sys(crate::engine::PROJECT_WORKFLOW_DIR, root.to_string_lossy().as_ref())
        .sys(crate::engine::PROJECT_RUN_DIR, root.to_string_lossy().as_ref());
    run_input.inputs = inputs;
    run_input.env = env;
    let mut stream = engine.run(run_input);
    let mut failed: Option<(String, String)> = None;
    while let Some(event) = stream.next().await {
        match event {
            Event::NodeFailed { node_id, error, handled: false, .. } if failed.is_none() => {
                failed = Some((node_id.to_string(), error));
            }
            Event::NodeSucceeded { node_id, outputs: step_outputs, .. } => {
                let given = step_outputs.iter().map(|(name, value)| (name.to_owned(), value.to_json())).collect();
                outputs.insert(node_id.to_string(), Json::Object(given));
            }
            Event::RunSucceeded { .. } => return Ok(()),
            Event::RunFailed { error, .. } => {
                return Err(match failed {
                    Some((id, error)) => Failure::Step { id, error },
                    None => Failure::NotRun(error),
                });
            }
            Event::RunAborted { reason, .. } => return Err(Failure::NotRun(reason.to_string())),
            Event::RunPaused { .. } => return Err(Failure::NotRun("a step asked a question".to_owned())),
            _ => {}
        }
    }
    Err(Failure::NotRun("the run ended without a result".to_owned()))
}

/// A problem for the model when a step reads something a SQL step did not give on the example
/// files, or a rule that guards empty facts raised its flag (the facts came out empty).
fn outputs_problem(flow_yaml: &str, outputs: &StepOutputs) -> Option<String> {
    let problems: Vec<String> = [
        crate::agent_builder::step_outputs::reads_missing_in_outputs(flow_yaml, outputs),
        crate::agent_builder::step_outputs::empty_guard_raised(flow_yaml, outputs),
        crate::agent_builder::step_outputs::attribution_entities_empty(flow_yaml, outputs),
    ]
    .into_iter()
    .flatten()
    .collect();
    (!problems.is_empty()).then(|| problems.join(". Also: "))
}

/// A run that could not start, in words for the person.
fn not_run(error: crate::error::AppError) -> Failure {
    Failure::NotRun(match error {
        crate::error::AppError::MissingPlugins(names) => {
            format!("{} {} not installed yet", names.join(", "), if names.len() == 1 { "is" } else { "are" })
        }
        other => other.to_string(),
    })
}

/// A failed step: a problem for the model when it is the SQL's fault, else a skip.
fn step_failure(subflow: &subflow::Subflow, id: &str, error: &str) -> Outcome {
    // A tile or card the plugin refuses is the draft's own fault, with the plugin's words for it.
    let is_ui = subflow.steps.iter().any(|(step, kind)| step == id && kind.starts_with("ui-render."));
    if is_ui && error.contains("invalid_input") {
        return Outcome::Problem(format!(
            "step `{id}` is refused when it runs on the example files: {}. Give the plugin only the fields it \
             lists, a tile `value` as a number or text of at most 60 characters (turn a true/false or a list \
             into text first) and no variable inside a tile, card or series: the whole list comes from one \
             step as `items: \"{{{{#<step>.data...#}}}}\"`",
            short(error)
        ));
    }
    let is_sql = subflow.steps.iter().any(|(step, kind)| step == id && kind == "duckdb.query");
    if !is_sql || !SQL_ERROR_MARKERS.iter().any(|marker| error.contains(marker)) {
        log::info!("the trial run stopped at step {id}, not a SQL error of the draft: {}", short(error));
        return Outcome::Passed;
    }
    Outcome::Problem(format!(
        "step `{id}` fails when it runs on the example files: {}. {}",
        short(error),
        sql_hint(error)
    ))
}

/// The error without DuckDB's `LINE 1:` excerpt and caret, cut to a short length.
fn short(error: &str) -> String {
    let first: Vec<&str> = error.split("\n\n").take(1).collect();
    let text = first.first().copied().unwrap_or(error).split_whitespace().collect::<Vec<_>>().join(" ");
    text.chars().take(MAX_ERROR_CHARS).collect()
}

/// What to do about the errors DuckDB gives most often for a model's SQL.
fn sql_hint(error: &str) -> &'static str {
    if error.contains("Ambiguous reference") {
        "Two tables in the query have a column with the same name: write it with its table or CTE name \
         (`per_country.DF`), or give one of them another name before the tables are joined. A `CROSS JOIN` of \
         two result sets that share a column name needs this"
    } else if error.contains("aliases cannot be used as part of an expression") {
        "A name given in the SELECT list is read inside its own expression, and no table has a column with that \
         name. Read the column the table has (look at its column names) and give the result a name no column \
         has, or group by the column itself and give the alias only in the SELECT list"
    } else if error.contains("Catalog Error") {
        "A table or function it names does not exist: use the table names the step gives (its inputs) and \
         DuckDB's own function names"
    } else {
        "Fix the SQL so DuckDB can run it on these files"
    }
}

/// The sentence for the person when the trial did not run.
fn skipped_sentence(reason: &str, language: Language) -> String {
    match language {
        Language::Indonesian => format!("Saya belum mencoba langkah SQL pada file contoh Anda: {reason}."),
        _ => format!("I did not try the SQL steps on your example files: {reason}."),
    }
}

/// `explanation` without the sentence that says the SQL steps were not tried, when an earlier reply of the chat said
/// the same already (round 19: "duckdb, excel-csv are not installed yet" came back in every one of five turns).
pub(super) fn without_repeated_skip(explanation: &str, earlier_replies: &[String], language: Language) -> String {
    let prefix = skipped_sentence("", language);
    let prefix = prefix.trim_end_matches('.');
    let Some(start) = explanation.find(prefix) else { return explanation.to_owned() };
    let end = explanation[start..].find(". ").map_or(explanation.len(), |at| start + at + 1);
    let sentence = explanation[start..end].trim_end_matches('\n');
    if !earlier_replies.iter().any(|reply| reply.contains(sentence)) {
        return explanation.to_owned();
    }
    let rest = explanation[end..].trim_start();
    let head = explanation[..start].trim_end();
    if head.is_empty() || rest.is_empty() {
        format!("{head}{rest}")
    } else {
        format!("{head} {rest}")
    }
}

/// The sentence for the person when a SQL step still failed on the example files after the
/// repair rounds.
pub(super) fn unresolved_sentence(problem: &str, language: Language) -> String {
    match language {
        Language::Indonesian => format!(
            "Saat saya coba pada file contoh Anda, satu langkah SQL masih gagal ({}). Periksa langkah itu sebelum agent dipakai.",
            problem.split(". ").next().unwrap_or(problem)
        ),
        _ => format!(
            "When I tried the SQL steps on your example files, one still failed ({}). Check it before you rely on the agent.",
            problem.split(". ").next().unwrap_or(problem)
        ),
    }
}

#[cfg(test)]
mod tests;
