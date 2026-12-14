//! "Check the agent with sample data": a test of the agent from a run the person approved.
//!
//! On the result screen of a run that succeeded, the person can have a test written into the project folder of the
//! agent: `tests/<slug>.sample.eval.yaml` for `graphrt eval`, with the inputs of that run, the sample data it reads
//! in `tests/data/` and a providers file in `tests/` that replays the model's answers from cassettes (`mode: auto`:
//! a missing one is recorded with the person's own key). When the run was recorded and every file is copied whole, the
//! cassettes are written from the recording, so the first `graphrt eval` is already offline and free.
//!
//! The folder can be pushed to GitHub, so the person's files are not copied as they are:
//!
//! 1. A CSV the workflow reads through a table with an allowlist (`keep_columns`) or hashed columns keeps only what
//!    the workflow keeps: the allowed columns, the hashed ones hashed, the dropped ones gone, at most
//!    [`SAMPLE_ROWS`] rows. This needs no consent.
//! 2. Any other file is copied whole (at most [`MAX_COPY_BYTES`]) and only after the person agreed that a copy of
//!    their data will be kept in the project folder ([`SamplePlan::needs_consent`]).
//!
//! What leaves the app is decided by `built::export_files`, which sends the rendered workflow, SQL and instruction
//! files and nothing else: `tests/data/` and the cassettes never reach GitHub or a zip. The cassettes hold requests
//! that passed the `pii_guard` of the workflow's model steps, since a blocked request is never sent.

use std::collections::BTreeMap;
use std::path::Path;

use graphrt_llm::replay::{cassette_key, Cassette, CASSETTE_VERSION};
use graphrt_llm::types::ChatRequest;
use graphrt_record::{Kind, Recording};
use serde::Serialize;
use serde_json::{json, Value as Json};

use super::{built, extras};
use crate::error::{AppError, AppResult};
use crate::recordings::RecordingStore;
use crate::storage::models::RunStatus;
use crate::storage::Database;

/// Most rows of a CSV kept as sample data.
pub const SAMPLE_ROWS: usize = 200;
/// Where the cassettes of the test are, next to its providers file.
const CASSETTES_DIR: &str = "tests/cassettes";
/// Largest file copied whole.
pub const MAX_COPY_BYTES: u64 = 5 * 1024 * 1024;

/// One input file of the run and what becomes of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SampleFile {
    /// The input of the workflow (`transactions`).
    pub input: String,
    /// The file name the person knows.
    pub name: String,
    /// `true` when the file is reduced to the columns the workflow keeps and a few rows; `false` when it is copied whole.
    pub reduced: bool,
}

/// What the check would write, for the person to read before it is written.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SamplePlan {
    pub agent_id: String,
    pub files: Vec<SampleFile>,
    /// A copy of the person's data (a file that is kept whole) would be kept in the project folder: they must agree.
    pub needs_consent: bool,
    /// Where the test is written, relative to the project folder.
    pub eval_path: String,
}

/// What was written.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SampleWritten {
    pub paths: Vec<String>,
}

/// How the workflow reads one file input: the settings of the table whose path is that input.
#[derive(Debug, Default, Clone)]
struct TableRule {
    keep: Vec<String>,
    hash: Vec<String>,
    drop: Vec<String>,
}

impl TableRule {
    fn reduces(&self) -> bool {
        !self.keep.is_empty() || !self.hash.is_empty()
    }
}

fn strings(value: Option<&Json>) -> Vec<String> {
    value.and_then(Json::as_array).into_iter().flatten().filter_map(|item| item.as_str().map(str::to_owned)).collect()
}

/// The rule of the table that reads the file input `variable`, when a `duckdb.query` step has one.
fn rule_of(document: &Json, variable: &str) -> TableRule {
    let reference = format!("{{{{#start.{variable}#}}}}");
    let nodes = document.pointer("/graph/nodes").and_then(Json::as_array).cloned().unwrap_or_default();
    for node in nodes.iter().filter(|node| node.get("type").and_then(Json::as_str) == Some("duckdb.query")) {
        for table in node.get("tables").and_then(Json::as_object).into_iter().flat_map(|tables| tables.values()) {
            let path = table.get("path").and_then(Json::as_str).unwrap_or_default();
            if path.contains(&reference) {
                return TableRule {
                    keep: strings(table.get("keep_columns")),
                    hash: strings(table.get("hash_columns")),
                    drop: strings(table.get("drop_columns")),
                };
            }
        }
    }
    TableRule::default()
}

fn is_csv(name: &str) -> bool {
    let lowered = name.to_lowercase();
    lowered.ends_with(".csv") || lowered.ends_with(".tsv")
}

fn file_name(path: &str) -> String {
    Path::new(path).file_name().map_or_else(|| "sample".to_owned(), |name| name.to_string_lossy().into_owned())
}

/// The file inputs of the document with the path the run gave each.
fn file_inputs(document: &Json, inputs: &Json) -> Vec<(String, String)> {
    let nodes = document.pointer("/graph/nodes").and_then(Json::as_array).cloned().unwrap_or_default();
    let Some(start) = nodes.iter().find(|node| node.get("type").and_then(Json::as_str) == Some("start")) else {
        return Vec::new();
    };
    start
        .get("variables")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
        .filter(|variable| variable.get("type").and_then(Json::as_str) == Some("file"))
        .filter_map(|variable| {
            let name = variable.get("variable")?.as_str()?.to_owned();
            let path = inputs.get(&name)?.as_str()?.to_owned();
            Some((name, path))
        })
        .collect()
}

/// A run's agent, document, folder and inputs, for a succeeded run of an agent that has a project folder.
struct Source {
    agent: crate::storage::models::Agent,
    document: Json,
    folder: std::path::PathBuf,
    main: String,
    inputs: Json,
}

fn source_of(db: &Database, run_id: &str) -> AppResult<Source> {
    let run = db.get_run(run_id)?;
    if run.status != RunStatus::Succeeded {
        return Err(AppError::InvalidInput("only a run that succeeded can become a test".into()));
    }
    let agent = db.get_agent(&run.agent_id)?;
    let folder = built::project_folder(db, &agent.id)?.ok_or_else(|| {
        AppError::InvalidInput("this agent is one document: it has no project folder for a test".into())
    })?;
    let main = built::main_workflow(db, &agent.id)?
        .ok_or_else(|| AppError::InvalidInput("this agent has no project folder for a test".into()))?;
    let document: Json =
        serde_saphyr::from_str(&agent.flow_yaml).map_err(|error| AppError::InvalidInput(error.to_string()))?;
    let inputs = db
        .get_run_inputs(run_id)?
        .ok_or_else(|| AppError::InvalidInput("the inputs of this run were not kept".into()))?;
    Ok(Source { agent, document, folder, main, inputs })
}

/// What a check from `run_id` would write.
///
/// # Errors
/// `InvalidInput` for a run that did not succeed or an agent that is one document.
pub fn plan(db: &Database, run_id: &str) -> AppResult<SamplePlan> {
    let source = source_of(db, run_id)?;
    let files: Vec<SampleFile> = file_inputs(&source.document, &source.inputs)
        .into_iter()
        .map(|(input, path)| {
            let name = file_name(&path);
            let reduced = is_csv(&name) && rule_of(&source.document, &input).reduces();
            SampleFile { input, name, reduced }
        })
        .collect();
    Ok(SamplePlan {
        needs_consent: files.iter().any(|file| !file.reduced),
        eval_path: eval_path(&source.agent.name),
        agent_id: source.agent.id,
        files,
    })
}

fn eval_path(name: &str) -> String {
    format!("tests/{}.sample.eval.yaml", crate::agent_builder::config_split::paths::slug(name))
}

/// A CSV text split into rows of cells (quotes, doubled quotes and line breaks inside quotes handled).
pub(crate) fn parse_csv(text: &str, separator: char) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let (mut row, mut cell, mut quoted) = (Vec::new(), String::new(), false);
    let mut characters = text.chars().peekable();
    while let Some(character) = characters.next() {
        match (quoted, character) {
            (true, '"') if characters.peek() == Some(&'"') => {
                cell.push('"');
                characters.next();
            }
            (true, '"') => quoted = false,
            (true, other) => cell.push(other),
            (false, '"') => quoted = true,
            (false, other) if other == separator => row.push(std::mem::take(&mut cell)),
            (false, '\n') => {
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
            }
            (false, '\r') => {}
            (false, other) => cell.push(other),
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    rows
}

fn write_csv_row(cells: &[String], separator: char) -> String {
    let quote = |cell: &str| {
        if cell.contains(separator) || cell.contains('"') || cell.contains('\n') {
            format!("\"{}\"", cell.replace('"', "\"\""))
        } else {
            cell.to_owned()
        }
    };
    cells.iter().map(|cell| quote(cell)).collect::<Vec<_>>().join(&separator.to_string())
}

fn hashed(value: &str) -> String {
    use sha2::{Digest, Sha256};
    if value.is_empty() {
        return String::new();
    }
    Sha256::digest(value.as_bytes()).iter().take(8).map(|byte| format!("{byte:02x}")).collect()
}

/// The sample of a CSV: the columns the rule keeps (all of them but the dropped ones when it names none), the hashed
/// columns hashed, the first [`SAMPLE_ROWS`] rows.
fn reduce_csv(text: &str, separator: char, rule: &TableRule) -> String {
    let rows = parse_csv(text, separator);
    let Some(header) = rows.first() else { return String::new() };
    let wanted: Vec<usize> = header
        .iter()
        .enumerate()
        .filter(|(_, name)| {
            let kept = rule.keep.is_empty() || rule.keep.contains(name) || rule.hash.contains(name);
            kept && !rule.drop.contains(name)
        })
        .map(|(index, _)| index)
        .collect();
    let hash_at: Vec<bool> = wanted.iter().map(|index| rule.hash.contains(&header[*index])).collect();
    let mut out =
        vec![write_csv_row(&wanted.iter().map(|index| header[*index].clone()).collect::<Vec<_>>(), separator)];
    for row in rows.iter().skip(1).take(SAMPLE_ROWS) {
        let cells: Vec<String> = wanted
            .iter()
            .zip(&hash_at)
            .map(|(index, hash)| {
                let value = row.get(*index).map_or("", String::as_str);
                if *hash {
                    hashed(value)
                } else {
                    value.to_owned()
                }
            })
            .collect();
        out.push(write_csv_row(&cells, separator));
    }
    out.join("\n") + "\n"
}

/// The providers file that replays the model's answers: one entry for each provider the workflow's model steps use.
fn providers_file(document: &Json) -> String {
    let nodes = document.pointer("/graph/nodes").and_then(Json::as_array).cloned().unwrap_or_default();
    let mut names: Vec<String> = nodes
        .iter()
        .filter_map(|node| node.pointer("/model/provider").and_then(Json::as_str).map(str::to_owned))
        .collect();
    names.sort();
    names.dedup();
    let entries: Vec<Json> = names
        .iter()
        .map(|name| {
            let key = match name.as_str() {
                "openai" => Some("OPENAI_API_KEY"),
                "anthropic" => Some("ANTHROPIC_API_KEY"),
                "gemini" => Some("GEMINI_API_KEY"),
                _ => None,
            };
            // With the provider's key known the first run records the answers; otherwise they are replayed only.
            match key {
                Some(key) => json!({ "name": name, "kind": "replay", "cassettes": "cassettes", "mode": "auto",
                    "upstream": { "kind": name, "api_key_env": key } }),
                None => json!({ "name": name, "kind": "replay", "cassettes": "cassettes", "mode": "replay" }),
            }
        })
        .collect();
    serde_saphyr::to_string(&json!({ "providers": entries })).unwrap_or_default()
}

/// Writes the test of the run into the agent's project folder.
///
/// # Errors
/// `InvalidInput` for a run that did not succeed, an agent that is one document, a copy the person did not agree to,
/// or a file that is too large to copy; disk errors.
pub fn write(db: &Database, recordings: &RecordingStore, run_id: &str, consent: bool) -> AppResult<SampleWritten> {
    let source = source_of(db, run_id)?;
    let plan = plan(db, run_id)?;
    if plan.needs_consent && !consent {
        return Err(AppError::InvalidInput(
            "a copy of your data would be kept in the project folder: agree to it first".into(),
        ));
    }
    let invalid = |error: std::io::Error| AppError::InvalidInput(error.to_string());
    let data_dir = source.folder.join("tests/data");
    std::fs::create_dir_all(&data_dir).map_err(invalid)?;
    let mut paths = Vec::new();
    let mut vars: BTreeMap<String, Json> = BTreeMap::new();
    for file in &plan.files {
        let path = source.inputs.get(&file.input).and_then(Json::as_str).unwrap_or_default();
        let target = data_dir.join(&file.name);
        if file.reduced {
            let separator = if file.name.to_lowercase().ends_with(".tsv") { '\t' } else { ',' };
            let text = std::fs::read_to_string(path).map_err(invalid)?;
            std::fs::write(&target, reduce_csv(&text, separator, &rule_of(&source.document, &file.input)))
                .map_err(invalid)?;
        } else {
            let size = std::fs::metadata(path).map_err(invalid)?.len();
            if size > MAX_COPY_BYTES {
                return Err(AppError::InvalidInput(format!(
                    "{} is {} MB: too large to keep a copy in the project folder",
                    file.name,
                    size / (1024 * 1024)
                )));
            }
            std::fs::copy(path, &target).map_err(invalid)?;
        }
        paths.push(format!("tests/data/{}", file.name));
        vars.insert(file.input.clone(), json!(format!("tests/data/{}", file.name)));
    }
    // The other inputs of the run (month, brand) are the test's own values.
    let mut values = serde_json::Map::new();
    if let Some(all) = source.inputs.as_object() {
        for (key, value) in all {
            values.insert(key.clone(), vars.get(key).cloned().unwrap_or_else(|| value.clone()));
        }
    }
    let providers_path = "tests/providers.sample.yaml";
    std::fs::write(source.folder.join(providers_path), providers_file(&source.document)).map_err(invalid)?;
    paths.push(providers_path.to_owned());
    let eval = extras::eval_file_with(
        &source.document,
        &source.agent.name,
        &source.main,
        Some((&values, "providers.sample.yaml")),
    )
    .ok_or_else(|| AppError::InvalidInput("the agent has no start step to test".into()))?;
    let eval_path = plan.eval_path.clone();
    std::fs::write(source.folder.join(&eval_path), eval).map_err(invalid)?;
    paths.push(eval_path);
    // The run was recorded and the test reads the same files it read: its model calls are the test's cassettes, so the
    // first `graphrt eval` is offline. A reduced file gives other prompts (and the recording holds the full data), so
    // nothing is taken from the recording then.
    if plan.files.iter().all(|file| !file.reduced) && recordings.has(run_id) {
        paths.extend(write_cassettes(&recordings.load(run_id)?, &source.folder)?);
    }
    Ok(SampleWritten { paths })
}

/// The model calls of `recording` as cassettes of `graphrt eval` in `tests/cassettes/`, one per request; the paths
/// written, relative to the project folder. A call with no answer (it failed) has none. A request that a `pii_guard`
/// stopped was never sent, so it is not in a recording; a masked one is there as it was sent.
fn write_cassettes(recording: &Recording, folder: &Path) -> AppResult<Vec<String>> {
    let internal = |what: &str, error: &dyn std::fmt::Display| AppError::Internal(format!("{what}: {error}"));
    let mut cassettes: BTreeMap<String, Cassette> = BTreeMap::new();
    for entry in recording.of_kind(Kind::Model) {
        let Some(deltas) = entry.output.as_ref().and_then(|output| output.get("deltas")) else { continue };
        let response = serde_json::from_value(deltas.clone())
            .map_err(|error| internal("a recorded model answer cannot be read", &error))?;
        let request: ChatRequest = serde_json::from_value(entry.input.clone())
            .map_err(|error| internal("a recorded model request cannot be read", &error))?;
        let key = cassette_key(&request).map_err(|error| internal("a cassette cannot be named", &error))?;
        let cassette = Cassette { version: CASSETTE_VERSION, key: key.clone(), request: entry.input.clone(), response };
        cassettes.insert(key, cassette);
    }
    if cassettes.is_empty() {
        return Ok(Vec::new());
    }
    let dir = folder.join(CASSETTES_DIR);
    std::fs::create_dir_all(&dir).map_err(|error| internal("the cassettes folder cannot be made", &error))?;
    let mut paths = Vec::new();
    for (key, cassette) in cassettes {
        let text = serde_json::to_string_pretty(&cassette)
            .map_err(|error| internal("a cassette cannot be written", &error))?;
        std::fs::write(dir.join(format!("{key}.json")), text)
            .map_err(|error| internal("a cassette cannot be written", &error))?;
        paths.push(format!("{CASSETTES_DIR}/{key}.json"));
    }
    Ok(paths)
}

#[cfg(test)]
mod tests;
