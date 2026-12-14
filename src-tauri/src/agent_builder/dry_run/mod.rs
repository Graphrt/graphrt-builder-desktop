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

pub(crate) mod model;
mod probe;
mod subflow;

use std::sync::OnceLock;

use serde::Deserialize;

const TRIAL_CONFIG: &str = include_str!("../trial_run.yaml");

/// The limits and lists of the trial run (`trial_run.yaml`).
#[derive(Debug, Clone, Deserialize)]
pub(super) struct TrialConfig {
    pub time_limit_seconds: u64,
    pub max_file_mb: u64,
    pub max_repairs: usize,
    pub run_plugin_prefixes: Vec<String>,
    pub install_plugins: bool,
    pub installable: Vec<String>,
    pub install_seconds: u64,
}

/// The config of the trial run.
pub(super) fn trial_config() -> &'static TrialConfig {
    static PARSED: OnceLock<TrialConfig> = OnceLock::new();
    PARSED.get_or_init(|| {
        serde_saphyr::from_str::<TrialConfig>(TRIAL_CONFIG).unwrap_or_else(|error| {
            log::error!("trial_run.yaml is not valid: {error}");
            TrialConfig {
                time_limit_seconds: 60,
                max_file_mb: 25,
                max_repairs: 1,
                run_plugin_prefixes: Vec::new(),
                install_plugins: false,
                installable: Vec::new(),
                install_seconds: 0,
            }
        })
    })
}

use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use futures::StreamExt;
use graphrt_core::{Event, IndexMap, RunInput, Value};
use serde_json::{json, Value as Json};

use super::file_structure::ExampleFileInfo;
use super::language::Language;
use crate::credentials::CredentialStore;
use crate::engine::{prepare_engine_and_env, ModelRegistrySource, RunScope};
use crate::error::AppResult;
use crate::flow::TrustedHosts;
use crate::plugins::run_env::RunPluginEnv;
use crate::storage::Database;

/// Largest example file the trial reads (bigger ones are left to the real run).
fn max_file_bytes() -> u64 {
    trial_config().max_file_mb * 1024 * 1024
}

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

/// How far the trial got.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Tried {
    /// Nothing was left to try (the draft has no step the trial runs).
    Nothing,
    /// The steps ran to the end.
    Ran,
    /// The run stopped at a step for a reason that is not the draft's fault (the computer's: a plugin not trusted, a file it
    /// may not read), so the steps after it were not tried: step, and what it said. Item 378's rerun 8 recorded such trials
    /// as "ran".
    StoppedAt(String, String),
}

/// Where the example files are on this computer: the paths of the build, or the references the
/// agent kept for its revisions (`saved_files`). An agent built before they were kept has none.
#[derive(Debug, Clone, Copy)]
pub(super) struct Samples<'a> {
    pub db: &'a Database,
    pub paths: &'a [String],
    /// The text of `config/settings.csv` the draft being tried reads, when it has one ([`super::settings_table`]).
    pub settings: Option<&'a str>,
}

/// The models of a trial: one made-up model, served as `openai` (the provider the model steps of the trial name).
#[derive(Debug)]
struct TrialModels;

impl ModelRegistrySource for TrialModels {
    fn build_registry(&self, _credentials: &CredentialStore, _db: &Database) -> AppResult<graphrt_llm::ModelRegistry> {
        Ok(graphrt_llm::ModelRegistry::new().with("openai", std::sync::Arc::new(model::SyntheticModel)))
    }
}

/// Why the plugins a trial needs could not be installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::agent_builder) enum InstallFailure {
    /// The config does not let the trial install them (or one of them is not on its list).
    NotAllowed,
    /// The app published no plugin service (a harness, a test).
    NoService,
    /// The plugin catalog or the download did not answer (no internet connection).
    Unreachable,
    /// The installs took longer than the config allows.
    TimedOut,
    /// The service refused or failed the install, with its short reason.
    Refused(String),
}

/// What installs the plugins a trial lacks: the app's own installer in a real build, a stand-in in a test.
pub(in crate::agent_builder) type Installer =
    dyn Fn(Vec<String>) -> futures::future::BoxFuture<'static, Result<(), InstallFailure>> + Send + Sync;

/// What one trial did, for the report of a round: whether it ran, and when it did not, why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TrialRecord {
    /// `ran`, `found a problem`, `nothing to try` or `skipped`.
    pub status: &'static str,
    /// Why it was skipped (the sentence the person gets), or the problem it found; empty when it ran clean.
    pub reason: String,
    /// The plugins it installed itself before it could run.
    pub installed: Vec<String>,
    /// The example files it was given (a test or a harness takes the records of its own build).
    pub paths: Vec<String>,
}

static RECORDS: std::sync::Mutex<Vec<TrialRecord>> = std::sync::Mutex::new(Vec::new());

/// The trials of the builds that were given the example files `paths`, oldest first, taken out (a harness writes them in
/// the report of the round; builds that run side by side keep their own).
#[cfg(test)]
pub(crate) fn take_records(paths: &[String]) -> Vec<TrialRecord> {
    let mut records = match RECORDS.lock() {
        Ok(records) => records,
        Err(poisoned) => poisoned.into_inner(),
    };
    let (mine, others): (Vec<TrialRecord>, Vec<TrialRecord>) =
        std::mem::take(&mut *records).into_iter().partition(|record| record.paths == paths);
    *records = others;
    mine
}

fn record(trial: TrialRecord) {
    log::info!(
        "trial run: {}{}{}",
        trial.status,
        if trial.reason.is_empty() { String::new() } else { format!(": {}", trial.reason) },
        if trial.installed.is_empty() { String::new() } else { format!(" (installed {})", trial.installed.join(", ")) }
    );
    match RECORDS.lock() {
        Ok(mut records) => records.push(trial),
        Err(poisoned) => poisoned.into_inner().push(trial),
    }
}

/// Runs the draft of `flow_yaml` on the example files at `samples.paths`: the model steps answered by a made-up model,
/// the approvals passed, the steps that send or change something left out. `files` is their structure (to tell which
/// file a `file` input stands for). A plugin the trial needs is installed first when the config allows it, as the app
/// installs a plugin; when that fails the person is told the agent was not tried, and why.
pub(super) async fn check(
    flow_yaml: &str,
    files: &[ExampleFileInfo],
    samples: Samples<'_>,
    language: Language,
) -> Outcome {
    check_with(flow_yaml, files, samples, language, &|names| Box::pin(install_missing(names))).await
}

/// [`check`] with the installer given.
pub(super) async fn check_with(
    flow_yaml: &str,
    files: &[ExampleFileInfo],
    samples: Samples<'_>,
    language: Language,
    install: &Installer,
) -> Outcome {
    let mut installed: Vec<String> = Vec::new();
    let (outcome, tried) = try_the_draft(flow_yaml, files, samples, language, install, &mut installed).await;
    // A step the trial could not reach is tried on its own: the plugin may refuse what the document wrote for it.
    let outcome = match outcome {
        Outcome::Passed => try_unreached_steps(flow_yaml, samples.db, language, install, &mut installed)
            .await
            .map_or(Outcome::Passed, Outcome::Problem),
        other => other,
    };
    let (status, reason) = status_of(&outcome, &tried);
    record(TrialRecord { status, reason, installed, paths: samples.paths.to_vec() });
    outcome
}

/// The problem the plugin steps the trial could not reach have of their own ([`probe`]), or `None`.
async fn try_unreached_steps(
    flow_yaml: &str,
    db: &Database,
    language: Language,
    install: &Installer,
    installed: &mut Vec<String>,
) -> Option<String> {
    let config = trial_config();
    let kept: Vec<String> = subflow::select(flow_yaml, subflow::Mode::Full(config), &[], &[])
        .map(|subflow| subflow.steps.into_iter().map(|(id, _)| id).collect())
        .unwrap_or_default();
    let mut tried_install = false;
    for probe in probe::candidates(flow_yaml, &kept, config) {
        let mut found = probe::run(db, &probe).await;
        if let (probe::Found::Missing(names), false) = (&found, tried_install) {
            // The plugin is installed as the trial installs the ones it runs; when it cannot be, the step is left alone.
            tried_install = true;
            if install(names.clone()).await.is_ok() {
                installed.extend(names.iter().cloned());
                found = probe::run(db, &probe).await;
            }
        }
        if let probe::Found::Refused(id, error) = found {
            let _ = language;
            return Some(format!(
                "step `{id}` is refused when it runs: {}. Give the plugin only values it accepts for the settings you wrote \
                 for the step (the plugin says which)",
                short(&error)
            ));
        }
    }
    None
}

/// What a trial is recorded as: `ran` only when the steps ran to the end; a run that stopped at a step for a reason that is
/// not the draft's fault is `stopped early` with the step, so a report does not count it as a trial that ran.
fn status_of(outcome: &Outcome, tried: &Tried) -> (&'static str, String) {
    match (outcome, tried) {
        (Outcome::Passed, Tried::Ran) => ("ran", String::new()),
        (Outcome::Passed, Tried::StoppedAt(step, said)) => ("stopped early", format!("at step `{step}`: {said}")),
        (Outcome::Passed, Tried::Nothing) => ("nothing to try", String::new()),
        (Outcome::Problem(problem), _) => ("found a problem", problem.chars().take(300).collect()),
        (Outcome::Skipped(note), _) => ("skipped", note.clone()),
    }
}

/// The trial itself. The second value says how far the steps got (a draft with nothing to try is not).
async fn try_the_draft(
    flow_yaml: &str,
    files: &[ExampleFileInfo],
    samples: Samples<'_>,
    language: Language,
    install: &Installer,
    installed: &mut Vec<String>,
) -> (Outcome, Tried) {
    let config = trial_config();
    // A file input with no example file leaves out the steps that read it, and so does a plugin that is not installed and
    // that the trial may not install; the rest is tried.
    let mut left_out: Vec<String> = Vec::new();
    let mut left_out_plugins: Vec<String> = Vec::new();
    let mut not_tried: Option<(Vec<String>, String)> = None;
    loop {
        let (subflow, inputs) = loop {
            let Some(subflow) = subflow::select(flow_yaml, subflow::Mode::Full(config), &left_out, &left_out_plugins)
            else {
                // Nothing is left to try. When plugins were left out, that is why: the person is told.
                return match not_tried {
                    Some((_, reason)) => (Outcome::Skipped(skipped_sentence(&reason, language)), Tried::Nothing),
                    None => (Outcome::Passed, Tried::Nothing),
                };
            };
            match inputs_for(&subflow, flow_yaml, files, samples.paths) {
                Ok(inputs) => break (subflow, inputs),
                Err(InputsError::NoExample(name)) if !left_out.contains(&name) => left_out.push(name),
                Err(InputsError::NoExample(name)) => {
                    let reason = format!("it has no example file for `{name}`");
                    return (Outcome::Skipped(skipped_sentence(&reason, language)), Tried::Nothing);
                }
                Err(InputsError::Other(reason)) => {
                    return (Outcome::Skipped(skipped_sentence(&reason, language)), Tried::Nothing)
                }
            }
        };
        let mut outputs = StepOutputs::new();
        let limit = Duration::from_secs(config.time_limit_seconds);
        // The rates file the app writes next to a report that converts money: a row for each market and no rate yet.
        let mut config_files: Vec<(&str, String)> = Vec::new();
        if super::markets::reads_file(flow_yaml) {
            config_files.push((super::markets::PATH, super::markets::skeleton(&super::currency::market_values(files))));
        }
        if super::settings_table::reads_file(flow_yaml) {
            let text = samples.settings.map(str::to_owned).or_else(|| super::settings_table::skeleton(flow_yaml));
            config_files.extend(text.map(|text| (super::settings_table::PATH, text)));
        }
        let mut ended = tokio::time::timeout(
            limit,
            run_collecting(samples.db, &subflow, inputs.clone(), &config_files, &mut outputs),
        )
        .await;
        let mut not_installed: Option<InstallFailure> = None;
        if let Ok(Err(Failure::Missing(names))) = &ended {
            match install(names.clone()).await {
                Ok(()) => {
                    installed.extend(names.iter().cloned());
                    outputs.clear();
                    ended = tokio::time::timeout(
                        limit,
                        run_collecting(samples.db, &subflow, inputs, &config_files, &mut outputs),
                    )
                    .await;
                }
                Err(failure) => not_installed = Some(failure),
            }
        }
        // A plugin that cannot be installed is left out with what reads it, and the rest is tried (item 378's rerun 6
        // skipped five of nine trials for a plugin, or for an example file, that only some steps needed).
        if let (Ok(Err(Failure::Missing(names))), Some(failure)) = (&ended, &not_installed) {
            let new: Vec<String> = names.iter().filter(|name| !left_out_plugins.contains(name)).cloned().collect();
            if !new.is_empty() {
                let reason = not_installed_reason(names, Some(failure), language);
                log::info!("the trial run leaves out the steps of {}: {reason}", new.join(", "));
                left_out_plugins.extend(new);
                not_tried = Some((names.clone(), reason));
                continue;
            }
        }
        // What the steps gave before the run ended is compared with what the later steps read, also
        // when a step after them failed: a rule that cannot read its facts is how that looks.
        let read_problem = || {
            outputs_problem(flow_yaml, &outputs)
                .or_else(|| super::deck_campaigns::coverage_problem(&outputs, files))
                .map_or(Outcome::Passed, Outcome::Problem)
        };
        // What ran clean is the trial of the steps that could run: the person is told which were not tried.
        let tried_part = |outcome: Outcome| match (outcome, &not_tried) {
            (Outcome::Passed, Some((names, _))) => Outcome::Skipped(partly_tried_sentence(names, language)),
            // The steps that read a file input no example file stands for were left out: that they were not tried is said,
            // not a pass (item 378's rerun 11: the saved run of uc10 failed on the query the trial had left out).
            (Outcome::Passed, None) if !left_out.is_empty() => {
                Outcome::Skipped(partly_tried_inputs_sentence(&left_out, language))
            }
            (other, _) => other,
        };
        return match ended {
            Err(_) => (
                Outcome::Skipped(skipped_sentence(
                    &format!("it took longer than {} seconds", config.time_limit_seconds),
                    language,
                )),
                Tried::Nothing,
            ),
            Ok(Ok(())) => (tried_part(read_problem()), Tried::Ran),
            Ok(Err(Failure::Missing(names))) => {
                let reason = not_installed_reason(&names, not_installed.as_ref(), language);
                log::info!("the trial run could not start: {reason}");
                (Outcome::Skipped(skipped_sentence(&reason, language)), Tried::Nothing)
            }
            Ok(Err(Failure::NotRun(reason))) => {
                log::info!("the trial run of the draft could not start: {reason}");
                (Outcome::Skipped(skipped_sentence(&short(&reason), language)), Tried::Nothing)
            }
            Ok(Err(Failure::Step { id, error, error_type })) => {
                match step_failure(&subflow, &id, &error, &error_type) {
                    Outcome::Passed => (tried_part(read_problem()), Tried::StoppedAt(id, short(&error))),
                    other => (other, Tried::Ran),
                }
            }
        };
    }
}

/// Why the trial could not start for lack of `names`, said to a person: that the agent was not tried and what they can do.
fn not_installed_reason(names: &[String], failure: Option<&InstallFailure>, language: Language) -> String {
    let list = names.join(", ");
    let is = names.len() == 1;
    match (language, failure) {
        (Language::Indonesian, Some(InstallFailure::Unreachable)) => format!(
            "{list} belum bisa diunduh sekarang (tidak ada koneksi internet atau katalog tidak menjawab), jadi agen ini belum diuji jalan. Sambungkan internet lalu minta saya mencoba lagi, atau periksa hasil run pertamanya dengan teliti"
        ),
        (Language::Indonesian, Some(InstallFailure::TimedOut)) => format!(
            "memasang {list} memakan waktu terlalu lama, jadi agen ini belum diuji jalan. Pasang dari halaman Plugin lalu minta saya mencoba lagi, atau periksa hasil run pertamanya dengan teliti"
        ),
        (Language::Indonesian, Some(InstallFailure::Refused(detail))) => format!(
            "{list} gagal dipasang ({detail}), jadi agen ini belum diuji jalan. Pasang dari halaman Plugin lalu minta saya mencoba lagi"
        ),
        (Language::Indonesian, _) => format!("{list} belum terpasang, jadi agen ini belum diuji jalan"),
        (_, Some(InstallFailure::Unreachable)) => format!(
            "{list} could not be downloaded just now (no internet connection, or the plugin catalog did not answer), so the agent has not been trial-run. Connect and ask me to try again, or check its first run closely"
        ),
        (_, Some(InstallFailure::TimedOut)) => format!(
            "installing {list} took too long, so the agent has not been trial-run. Install {} from the Plugins page and ask me to try again, or check its first run closely",
            if is { "it" } else { "them" }
        ),
        (_, Some(InstallFailure::Refused(detail))) => format!(
            "{list} could not be installed ({detail}), so the agent has not been trial-run. Install {} from the Plugins page and ask me to try again",
            if is { "it" } else { "them" }
        ),
        (_, _) => format!("{list} {} not installed yet, so the agent has not been trial-run", if is { "is" } else { "are" }),
    }
}

/// Installs the plugins the trial lacks, from the official catalog with the permissions each declares (the way the
/// Install button of the app does), when the config lists them and allows it.
async fn install_missing(names: Vec<String>) -> Result<(), InstallFailure> {
    let config = trial_config();
    if !config.install_plugins {
        return Err(InstallFailure::NotAllowed);
    }
    install_listed(names, &config.installable, Duration::from_secs(config.install_seconds)).await
}

/// Installs the plugins a finished draft uses that the computer lacks and the trial's list allows, when there was no
/// trial to do it (a chatbot with no example file): a chatbot whose steps use `pii-mask` answered nothing in item 378's
/// rerun 6 (uc02: "this agent needs plugins that are not installed: Pii Mask"), because nothing installed it. A plugin
/// outside the list is left to the person (their Install button), and a failure is only logged. Returns the names
/// installed.
pub(super) async fn install_used_plugins(flow_yaml: &str) -> Vec<String> {
    let config = trial_config();
    if !config.install_plugins {
        return Vec::new();
    }
    let names: Vec<String> = crate::flow::find_missing_plugins(flow_yaml)
        .into_iter()
        .filter(|name| config.installable.contains(name))
        .collect();
    if names.is_empty() {
        return names;
    }
    match install_listed(names.clone(), &config.installable, Duration::from_secs(config.install_seconds)).await {
        Ok(()) => {
            log::info!("installed {} for the agent's steps", names.join(", "));
            names
        }
        Err(failure) => {
            log::info!("the plugins {} the agent uses could not be installed: {failure:?}", names.join(", "));
            Vec::new()
        }
    }
}

/// Installs `names` from the official catalog with the permissions each declares (as the app's Install button does),
/// when every one of them is in `allowed`, within `limit`. The trial run and the check against the request use it.
pub(in crate::agent_builder) async fn install_listed(
    names: Vec<String>,
    allowed: &[String],
    limit: Duration,
) -> Result<(), InstallFailure> {
    if names.iter().any(|name| !allowed.contains(name)) {
        return Err(InstallFailure::NotAllowed);
    }
    let Some(service) = crate::plugins::active::current_search() else { return Err(InstallFailure::NoService) };
    let work = async {
        let catalog = service.catalog(false).await.map_err(|error| {
            log::info!("the trial run could not read the plugin catalog: {error}");
            InstallFailure::Unreachable
        })?;
        for name in &names {
            let entry = catalog
                .plugins
                .iter()
                .find(|entry| &entry.name == name)
                .ok_or_else(|| InstallFailure::Refused(format!("{name} is not in the catalog")))?;
            service.install(name, &entry.permissions.clone()).await.map_err(|error| {
                log::info!("the trial run could not install {name}: {error}");
                InstallFailure::Refused(short(&error.to_string()))
            })?;
        }
        Ok(())
    };
    match tokio::time::timeout(limit, work).await {
        Ok(result) => result,
        Err(_) => {
            log::info!("the trial run could not install {} in time", names.join(", "));
            Err(InstallFailure::TimedOut)
        }
    }
}

/// What the trial run gives each input: the path of the example file for a `file` input, a
/// sample for the others.
fn inputs_for(
    subflow: &subflow::Subflow,
    flow_yaml: &str,
    files: &[ExampleFileInfo],
    paths: &[String],
) -> Result<IndexMap<String, Value>, InputsError> {
    let nodes: Vec<Json> = serde_saphyr::from_str::<Json>(flow_yaml)
        .ok()
        .and_then(|document| document.pointer("/graph/nodes").and_then(Json::as_array).cloned())
        .unwrap_or_default();
    let by_name: HashMap<String, &String> = paths
        .iter()
        .filter_map(|path| Path::new(path.trim()).file_name().map(|name| (name.to_string_lossy().into_owned(), path)))
        .collect();
    let filtered = filter_inputs(&nodes, files);
    let mut values = IndexMap::new();
    for input in &subflow.inputs {
        if !input.is_file {
            let value = filtered.get(&input.name).cloned().unwrap_or_else(|| input.sample.clone());
            values.insert(input.name.clone(), Value::from_json(value));
            continue;
        }
        if paths.is_empty() {
            return Err(InputsError::NoExample(input.name.clone()));
        }
        let file = super::input_files::file_of_input(&nodes, &input.name, files)
            .ok_or_else(|| InputsError::NoExample(input.name.clone()))?;
        let path = by_name
            .get(&file.name)
            .ok_or_else(|| InputsError::Other(format!("the example file {} is not on this computer", file.name)))?;
        let Ok(metadata) = std::fs::metadata(path.trim()) else {
            return Err(InputsError::Other(format!("the example file {} is not on this computer", file.name)));
        };
        if metadata.len() > max_file_bytes() {
            return Err(InputsError::Other(format!("{} is larger than {} MB", file.name, trial_config().max_file_mb)));
        }
        values.insert(input.name.clone(), Value::from(path.trim().to_owned()));
    }
    Ok(values)
}

/// The text inputs that feed a filter of a brand, store or market column (`params: { brands: "{{#start.brands#}}" }` and
/// `list_contains(string_split($brands, ','), DF)` or `Country = $country`), each with a value the example file's column
/// holds: the agent's own default when the column holds every value of it, else the column's first values. A value the
/// data does not hold would give empty facts and a trial that blames the draft for it (round 24).
pub(in crate::agent_builder) fn filter_inputs(nodes: &[Json], files: &[ExampleFileInfo]) -> HashMap<String, Json> {
    use super::file_structure::ValueColumn;
    let columns: Vec<&ValueColumn> = files.iter().flat_map(|file| file.value_columns.iter()).collect();
    let mut found = HashMap::new();
    let defaults: HashMap<String, String> = nodes
        .iter()
        .find(|node| node.get("type").and_then(Json::as_str) == Some("start"))
        .and_then(|start| start.get("variables")?.as_array())
        .into_iter()
        .flatten()
        .filter_map(|variable| {
            Some((variable.get("variable")?.as_str()?.to_owned(), variable.get("default")?.as_str()?.to_owned()))
        })
        .collect();
    for node in nodes.iter().filter(|node| node.get("type").and_then(Json::as_str) == Some("duckdb.query")) {
        let Some(params) = node.get("params").and_then(Json::as_object) else { continue };
        let sql: String = super::sql_checks::sql_texts(node).join("\n");
        let lowered = sql.to_lowercase();
        for (param, source) in params {
            let Some(input) = source
                .as_str()
                .and_then(|text| text.strip_prefix("{{#start."))
                .and_then(|rest| rest.strip_suffix("#}}"))
            else {
                continue;
            };
            let marker = format!("${}", param.to_lowercase());
            let Some(at) = lowered.find(&marker) else { continue };
            let names: Vec<String> =
                columns.iter().map(|column| column.column.trim_matches('"').to_lowercase()).collect();
            let word = |text: &str, name: &str| {
                regex::Regex::new(&format!(r"\b{}\b", regex::escape(name))).is_ok_and(|regex| regex.is_match(text))
            };
            // `DF = $df`, `Country IN ($countries)`: the column compared with the parameter.
            let compared = regex::Regex::new(&format!(
                r#"(?i)"?(\w+)"?\s*(?:=|in\b|like\b)\s*\(?\s*{}\b"#,
                regex::escape(&marker)
            ))
            .ok()
            .and_then(|regex| regex.captures(&lowered).map(|found| found[1].to_owned()))
            .filter(|name| names.contains(name));
            // `list_contains(string_split($brands, ','), DF)`, `Country IN (SELECT unnest(split($countries)))`: the
            // column named in the condition (from the `where` or `and` before the parameter) it belongs to.
            let tested = || {
                let before = &lowered[..at];
                let start = ["where ", " and ", " on "].iter().filter_map(|keyword| before.rfind(keyword)).max()?;
                if at - start > 300 {
                    return None;
                }
                // The condition ends at the next `and` (or `group by`) after the parameter.
                let after = &lowered[at..];
                let end = [" and ", " group by", " order by", " having "]
                    .iter()
                    .filter_map(|keyword| after.find(keyword))
                    .min()
                    .map_or(lowered.len().min(at + 200), |found| at + found);
                let span = &lowered[start..end.min(lowered.len())];
                names
                    .iter()
                    .filter(|name| word(span, name))
                    .min_by_key(|name| {
                        regex::Regex::new(&format!(r"\b{}\b", regex::escape(name)))
                            .ok()
                            .and_then(|regex| regex.find(span).map(|found| found.start()))
                            .unwrap_or(usize::MAX)
                    })
                    .cloned()
            };
            let Some(name) = compared.or_else(tested) else { continue };
            let Some(column) = columns.iter().find(|column| column.column.trim_matches('"').to_lowercase() == name)
            else {
                continue;
            };
            let default = defaults.get(input).filter(|default| {
                let tokens: Vec<&str> = default.split(',').map(str::trim).filter(|token| !token.is_empty()).collect();
                !tokens.is_empty() && tokens.iter().all(|token| column.values.iter().any(|value| value == token))
            });
            let value =
                default.cloned().unwrap_or_else(|| column.values.iter().take(5).cloned().collect::<Vec<_>>().join(","));
            found.insert(input.to_owned(), json!(value));
        }
    }
    found
}

/// Why the inputs of the trial could not be made.
#[derive(Debug)]
enum InputsError {
    /// No example file stands for this `file` input.
    NoExample(String),
    Other(String),
}

impl std::fmt::Display for InputsError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            InputsError::NoExample(name) => write!(formatter, "it has no example file for `{name}`"),
            InputsError::Other(reason) => formatter.write_str(reason),
        }
    }
}

/// Why the trial did not reach the end.
#[derive(Debug)]
enum Failure {
    /// The engine could not be built or started (a plugin is not installed, a file refused).
    NotRun(String),
    /// Plugins the draft's steps need are not installed.
    Missing(Vec<String>),
    /// A step failed.
    Step { id: String, error: String, error_type: String },
}

/// What each step that ran gave, by step id: `{ "data": ..., ... }` as its output names.
type StepOutputs = HashMap<String, Json>;

#[cfg(test)]
async fn run(db: &Database, subflow: &subflow::Subflow, inputs: IndexMap<String, Value>) -> Result<(), Failure> {
    run_collecting(db, subflow, inputs, &[], &mut StepOutputs::new()).await
}

/// Runs the trial; `outputs` gets what each step gave as it succeeds.
async fn run_collecting(
    db: &Database,
    subflow: &subflow::Subflow,
    mut inputs: IndexMap<String, Value>,
    config: &[(&str, String)],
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
    for (path, text) in config {
        let target = root.join(path);
        std::fs::create_dir_all(target.parent().unwrap_or(&root))
            .and_then(|()| std::fs::write(&target, text))
            .map_err(|error| Failure::NotRun(format!("could not write the file {path} ({error})")))?;
    }
    for input in subflow.inputs.iter().filter(|input| input.is_file) {
        let Some(Value::String(path)) = inputs.get(&input.name) else { continue };
        let source = Path::new(path.as_ref());
        let Some(name) = source.file_name() else { continue };
        std::fs::copy(source, root.join("uploads").join(name))
            .map_err(|error| Failure::NotRun(format!("could not copy an example file ({error})")))?;
    }
    // A deck map written in the document is a file below the folder when the plugin reads it, as in a real run.
    let yaml = crate::deck_map::materialize(&subflow.yaml, &root).unwrap_or_else(|_| subflow.yaml.clone());
    let plugins = crate::agent_files::abilities::local_file_plugins(&yaml);
    let plugin_env = RunPluginEnv {
        project: Default::default(),
        defaults: crate::plugins::run_env::folder_defaults(&plugins, &root, &output),
        ..Default::default()
    };
    let credentials = CredentialStore::in_memory();
    // The made-up model is served as `openai`, which a run asks a key for before it starts: any text is one.
    let _ = credentials.set_api_key(crate::credentials::ModelProvider::Openai, "trial-run");
    let trusted_hosts = TrustedHosts::none();
    let scope = RunScope { agent_id: None, trusted_hosts: &trusted_hosts, files: None, plugin_env: Some(&plugin_env) };
    let (engine, env) =
        prepare_engine_and_env(&yaml, &scope, &credentials, db, &TrialModels, graphrt_core::tool::ToolRegistry::new())
            .map_err(not_run)?;
    crate::engine::attach_chosen_files(&yaml, &mut inputs).map_err(|error| Failure::NotRun(error.to_string()))?;
    let mut run_input = RunInput::new()
        .sys(crate::engine::PROJECT_WORKFLOW_DIR, root.to_string_lossy().as_ref())
        .sys(crate::engine::PROJECT_RUN_DIR, root.to_string_lossy().as_ref());
    run_input.inputs = inputs;
    run_input.env = env;
    let mut stream = engine.run(run_input);
    let mut failed: Option<(String, String, String)> = None;
    // The events that tell which items failed in a run that goes on (see `partial_run`).
    let mut seen: Vec<Json> = Vec::new();
    while let Some(event) = stream.next().await {
        let keeps = match &event {
            Event::NodeStarted { .. } | Event::NodeFailed { .. } => true,
            Event::NodeSucceeded { outputs, .. } => outputs.contains_key("errors"),
            _ => false,
        };
        if keeps {
            seen.extend(serde_json::to_value(&event).ok());
        }
        match event {
            Event::NodeFailed { node_id, error, error_type, handled: false, .. } if failed.is_none() => {
                failed = Some((node_id.to_string(), error, error_type));
            }
            Event::NodeSucceeded { node_id, outputs: step_outputs, .. } => {
                let given = step_outputs.iter().map(|(name, value)| (name.to_owned(), value.to_json())).collect();
                outputs.insert(node_id.to_string(), Json::Object(given));
            }
            Event::RunSucceeded { .. } => return partial_failure(&subflow.yaml, &seen),
            Event::RunFailed { error, .. } => {
                return Err(match failed {
                    Some((id, error, error_type)) => Failure::Step { id, error, error_type },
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

/// A run that ended well with items that failed is a failed trial when the document is to blame: the first step whose items
/// failed, with how many. What a model's made-up answer could have caused is not (`partial_run::split`).
fn partial_failure(flow_yaml: &str, events: &[Json]) -> Result<(), Failure> {
    let split = super::partial_run::split(flow_yaml, crate::run_summary::partial_failures(events));
    if let Some(note) = super::partial_run::suspect_note(&split.suspect, Language::English) {
        log::info!("the trial run: {note}");
    }
    let Some(first) = split.real.first() else { return Ok(()) };
    Err(Failure::Step {
        id: first.failed_steps.first().cloned().unwrap_or_else(|| first.step_id.clone()),
        error: super::partial_run::sentences(&split.real, Language::English),
        error_type: "partial".to_owned(),
    })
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

/// A run that could not start.
fn not_run(error: crate::error::AppError) -> Failure {
    match error {
        crate::error::AppError::MissingPlugins(names) => Failure::Missing(names),
        other => Failure::NotRun(other.to_string()),
    }
}

/// A failed step: a problem for the model when it is the draft's own fault (its SQL, its parameters, a rule it wrote, a
/// name or a map the plugin refuses, personal data in what it sends to a model), else a skip: a plugin that is not
/// trusted, a file it may not read, a step that took too long are the computer's.
fn step_failure(subflow: &subflow::Subflow, id: &str, error: &str, error_type: &str) -> Outcome {
    let kind = subflow.steps.iter().find(|(step, _)| step == id).map(|(_, kind)| kind.as_str()).unwrap_or_default();
    // A tile or card the plugin refuses is the draft's own fault, with the plugin's words for it.
    if kind.starts_with("ui-render.") && (error.contains("invalid_input") || error_type == "invalid_input") {
        return Outcome::Problem(format!(
            "step `{id}` is refused when it runs on the example files: {}. Give the plugin only the fields it \
             lists, a tile `value` as a number or text of at most 60 characters (turn a true/false or a list \
             into text first) and no variable inside a tile, card or series: the whole list comes from one \
             step as `items: \"{{{{#<step>.data...#}}}}\"`",
            short(error)
        ));
    }
    let sql_fault = kind == "duckdb.query"
        && (SQL_ERROR_MARKERS.iter().any(|marker| error.contains(marker))
            || (error.contains("Permission Error") && error.contains("file system operations")));
    if sql_fault {
        return Outcome::Problem(format!(
            "step `{id}` fails when it runs on the example files: {}. {}",
            short(error),
            sql_hint(error)
        ));
    }
    let own_fault = match error_type {
        // A setting the step refuses: a parameter the SQL reads and the step does not pass, a rule whose expression
        // calls what the engine does not have, an output name with a folder.
        "invalid_input" if kind == "rule-check" => Some(
            "A rule's expression has the engine's filters (`length`, `string`, `default`, `is none`, `is number`...) and \
             no methods on a value: `.split(...)`, `.items()` and `.lower()` do not exist. Give the rule the list or the \
             number it needs as a value computed by the SQL step, and compare with a filter",
        ),
        "invalid_input" => Some("Fix the step so the engine accepts it"),
        // The run went to its end and some items failed on the way (`partial_failure`): the error says which and how many.
        "partial" => Some(
            "The run ended, but not every item of the example files went through: look at what the failing items have in \
             common in the error and make the step accept it (a default for a value they do not have, a check before \
             the step, or a path for the item that has none), so every item has a result",
        ),
        // A check the draft has stops on what the steps before it made of the example files: the real run stops on the
        // same data (item 378's rerun 8, uc10: the trial said "not a fault of the draft" and the saved agent never ran).
        "text_check" => Some(
            "A `text-check` that stops the run found personal data in what the steps before it made from your files: hash \
             or drop those columns in the SQL, or give the check `on_fail: output` with a rule that leaves the value out, \
             when the data is not the person's (the owner's own settings are not checked at all)",
        ),
        // What a step would send to a model holds personal data of the example files.
        "pii_detected" => Some(
            "The model would be given personal data of your files: hash or drop those columns in the SQL before the \
             step that reads them",
        ),
        // The deck map the plugin cannot read.
        "not_found" if kind.starts_with("pptx-template.") && error.contains("map") => Some(
            "Write the deck map as a mapping (`version: 1` and `slides:`), not a list or a path that does not exist",
        ),
        _ => None,
    };
    match own_fault {
        Some(hint) => {
            Outcome::Problem(format!("step `{id}` fails when it runs on the example files: {}. {hint}", short(error)))
        }
        None => {
            log::info!("the trial run stopped at step {id} ({error_type}), not a fault of the draft: {}", short(error));
            Outcome::Passed
        }
    }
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
    } else if error.contains("No function matches") && error.contains("VARCHAR") {
        "A column read from a file as text (an empty column is text, a rate not given yet too) is used as a number: \
         read it with `TRY_CAST(column AS DOUBLE)`, which gives none where there is no number, and let a rule flag it"
    } else if error.contains("Catalog Error") {
        "A table or function it names does not exist: use the table names the step gives (its inputs) and \
         DuckDB's own function names"
    } else {
        "Fix the SQL so DuckDB can run it on these files"
    }
}

/// The sentence for the person when the trial ran without the steps of plugins it could not install.
fn partly_tried_sentence(names: &[String], language: Language) -> String {
    let list = names.join(", ");
    match language {
        Language::Indonesian => format!(
            "Saya sudah mencoba langkah agen ini pada file contoh Anda, kecuali langkah {list} (belum terpasang dan tidak bisa saya pasang sekarang). Periksa langkah itu dengan teliti pada run pertama."
        ),
        _ => format!(
            "I tried the steps of this agent on your example files, except those of {list} (not installed, and I could not install {} just now). Check {} closely on the first run.",
            if names.len() == 1 { "it" } else { "them" },
            if names.len() == 1 { "that step" } else { "those steps" }
        ),
    }
}

/// The sentence for the person when the trial did not run.
/// The trial ran what it could, and the steps that read the file inputs `inputs` (no example file stands for them) were
/// left out.
fn partly_tried_inputs_sentence(inputs: &[String], language: Language) -> String {
    let list = inputs.iter().map(|name| format!("`{name}`")).collect::<Vec<_>>().join(", ");
    match language {
        Language::Indonesian => format!(
            "Saya sudah mencoba langkah agen ini pada file contoh Anda, kecuali langkah yang membaca input file {list}: tidak ada file contoh untuk itu. Periksa langkah itu dengan teliti pada run pertama."
        ),
        _ => format!(
            "I tried the steps of this agent on your example files, except the steps that read the file input {list}: no example file stands for it. Check those steps closely on the first run."
        ),
    }
}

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
