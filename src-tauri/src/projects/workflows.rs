//! The workflow files of a project folder: which are there, which one is the main workflow,
//! the workflows it runs (`workflow` nodes and `agent` subagents, graphrt#225) and the
//! prompt files its messages read (`prompt_template: [{file: ...}]`) and the SQL files its
//! `duckdb.query` steps read (`file: metrics/x.sql`, also in `queries`).
//!
//! Like `graphrt run`, a workflow runs the workflows named after the files next to it
//! (`narasi-df` is `narasi-df.yaml` in the same folder), and a prompt file is named relative
//! to the workflow that reads it. The app reads the prompt files into the workflow text
//! (graphrt's own [`graphrt_core::prompt_files::inline`]), so a saved copy runs the same rules
//! the folder had when it was read. Prompt files must stay inside the project folder.
//!
//! SQL files are read in the same way: the saved workflow holds the SQL text (`sql:`) where the
//! folder's workflow named a `.sql` file, so a version, an Undo, a paused run and an online copy
//! carry the SQL the folder had. The plugin reads such a file relative to the project folder
//! (the nearest `graphrt.yaml` at or above the workflow, else the workflow's folder), so that is
//! where the app looks. Fixed lookup tables (`tables: {x: config/markets.csv}`) stay files on
//! disk (a table is read by the plugin from the folder at run time) but are part of the
//! fingerprint, so editing one makes a new version.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Component, Path, PathBuf};

use serde_json::Value as Json;
use sha2::{Digest, Sha256};

use crate::credentials::ModelProvider;
use crate::error::{AppError, AppResult};

/// Largest workflow file read.
const MAX_WORKFLOW_BYTES: u64 = 2 * 1024 * 1024;
/// Largest prompt file read.
const MAX_PROMPT_FILE_BYTES: u64 = 1024 * 1024;
/// Largest SQL file read (the duckdb plugin's own limit).
const MAX_SQL_FILE_BYTES: u64 = 256 * 1024;
/// Largest fixed lookup table (CSV) that is hashed into the fingerprint.
const MAX_CONFIG_FILE_BYTES: u64 = 5 * 1024 * 1024;
/// Most workflow files looked at in one folder.
const MAX_WORKFLOW_FILES: usize = 200;
/// Most workflows one main workflow may reach.
pub const MAX_LINKED_WORKFLOWS: usize = 32;

/// One workflow file of the project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkflowFile {
    /// Path relative to the project folder, with `/` separators.
    pub relative_path: String,
    /// The file name without its extension: the name `workflow` nodes run it by.
    pub stem: String,
    /// The document's `name`, when it has one.
    pub name: Option<String>,
    pub description: Option<String>,
    /// The workflows it runs, by name, in the order its nodes name them.
    pub calls: Vec<String>,
}

/// The main workflow and what it reaches, read from the folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadProject {
    /// The main workflow, its prompt files read in (YAML text).
    pub main_yaml: String,
    /// The workflows it runs (and those run in turn), by name, their prompt files read in.
    pub linked: Vec<(String, String)>,
    /// Prompt files read, relative to the project folder, sorted.
    pub prompt_files: Vec<String>,
    /// SQL files read into the workflows, relative to the project folder, sorted.
    pub sql_files: Vec<String>,
    /// Fixed lookup tables (`config/*.csv`) the workflows read, relative to the project
    /// folder, sorted: hashed, not read in.
    pub config_files: Vec<String>,
    /// SHA-256 over every file read (config, workflows, prompt files, SQL files, lookup
    /// tables): changes when any of them changes.
    pub fingerprint: String,
}

/// The workflow files in `folders` (each once, sorted by path).
///
/// # Errors
/// `InvalidInput` when a folder holds more than [`MAX_WORKFLOW_FILES`] YAML or JSON files.
pub fn find_workflows(root: &Path, folders: &[PathBuf]) -> AppResult<Vec<WorkflowFile>> {
    let mut found = Vec::new();
    let mut seen = BTreeSet::new();
    for folder in folders {
        let Ok(entries) = std::fs::read_dir(folder) else { continue };
        let mut paths: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
            .map(|entry| entry.path())
            .filter(|path| is_workflow_extension(path) && !is_project_config(path))
            .collect();
        if paths.len() > MAX_WORKFLOW_FILES {
            return Err(AppError::InvalidInput(format!(
                "{} holds more than {MAX_WORKFLOW_FILES} YAML files; choose the folder of one project",
                display_relative(root, folder)
            )));
        }
        paths.sort();
        for path in paths {
            let Ok(canonical) = std::fs::canonicalize(&path) else { continue };
            if !seen.insert(canonical) {
                continue;
            }
            // Files that are not workflows (other YAML of the project) are skipped quietly.
            let Ok(document) = read_document(&path) else { continue };
            if !document.get("graph").is_some_and(Json::is_object) {
                continue;
            }
            found.push(WorkflowFile {
                relative_path: display_relative(root, &path),
                stem: file_stem(&path),
                name: text_field(&document, "name"),
                description: text_field(&document, "description"),
                calls: called_workflows(&document),
            });
        }
    }
    Ok(found)
}

/// The workflows no other workflow of the same folder runs: the ones a person starts.
pub fn main_candidates(workflows: &[WorkflowFile]) -> Vec<&WorkflowFile> {
    workflows
        .iter()
        .filter(|candidate| {
            !workflows.iter().any(|other| {
                other.relative_path != candidate.relative_path
                    && other.calls.contains(&candidate.stem)
                    && same_folder(other, candidate)
            })
        })
        .collect()
}

fn same_folder(left: &WorkflowFile, right: &WorkflowFile) -> bool {
    Path::new(&left.relative_path).parent() == Path::new(&right.relative_path).parent()
}

/// Reads the main workflow at `main` (relative to `root`) with the workflows it reaches and
/// their prompt files. `config_file` (when there is one) is part of the fingerprint.
///
/// # Errors
/// `InvalidInput` in plain words: a missing or unreadable workflow, a workflow it runs that has
/// no file next to it, a prompt file that is missing, empty or outside the project folder, or
/// more than [`MAX_LINKED_WORKFLOWS`] workflows.
pub fn read_project(
    root: &Path,
    main: &str,
    config_file: Option<&Path>,
    model: Option<&(ModelProvider, String)>,
) -> AppResult<ReadProject> {
    let main_path = inside_root(root, &root.join(main))
        .ok_or_else(|| AppError::InvalidInput(format!("the workflow {main} is not inside the project folder")))?;
    let folder = main_path.parent().map(Path::to_path_buf).unwrap_or_else(|| root.to_path_buf());
    let mut hashed: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    if let Some(config) = config_file {
        let bytes = std::fs::read(config).map_err(|error| unreadable(root, config, &error))?;
        hashed.insert(display_relative(root, config), bytes);
    }
    let mut files = ReadFiles::default();
    let main_yaml = with_model(read_inlined(root, &main_path, &mut hashed, &mut files)?, model, main)?;
    let mut linked: Vec<(String, String)> = Vec::new();
    let mut queue: VecDeque<(String, String)> =
        called_workflows(&parse_yaml(&main_yaml, main)?).into_iter().map(|name| (main.to_owned(), name)).collect();
    while let Some((caller, name)) = queue.pop_front() {
        if linked.iter().any(|(linked_name, _)| *linked_name == name) {
            continue;
        }
        if linked.len() >= MAX_LINKED_WORKFLOWS {
            return Err(AppError::InvalidInput(format!(
                "{main} runs more than {MAX_LINKED_WORKFLOWS} other workflows, more than the app links to one agent"
            )));
        }
        let path = workflow_file(&folder, &name).ok_or_else(|| {
            AppError::InvalidInput(format!(
                "{caller} runs the workflow {name}, but {} has no {name}.yaml next to it",
                display_relative(root, &folder)
            ))
        })?;
        let yaml = with_model(read_inlined(root, &path, &mut hashed, &mut files)?, model, &name)?;
        let calls = called_workflows(&parse_yaml(&yaml, &name)?);
        queue.extend(calls.into_iter().map(|next| (display_relative(root, &path), next)));
        linked.push((name, yaml));
    }
    Ok(ReadProject {
        main_yaml,
        linked,
        prompt_files: files.prompt.into_iter().collect(),
        sql_files: files.sql.into_iter().collect(),
        config_files: files.config.into_iter().collect(),
        fingerprint: fingerprint(&hashed),
    })
}

/// Node kinds whose `model` `graphrt run --model` (and `model:` of `graphrt.yaml`) replaces.
const MODEL_NODE_KINDS: &[&str] = &["llm", "question-classifier", "parameter-extractor", "agent"];

/// `yaml` with every AI step on `model` (graphrt's `apply_model_override`); as it is without one.
fn with_model(yaml: String, model: Option<&(ModelProvider, String)>, what: &str) -> AppResult<String> {
    let Some((provider, name)) = model else { return Ok(yaml) };
    let mut document = parse_yaml(&yaml, what)?;
    let nodes = document.get_mut("graph").and_then(|graph| graph.get_mut("nodes")).and_then(Json::as_array_mut);
    for node in nodes.into_iter().flatten() {
        let config = match node.get("data").is_some_and(Json::is_object) {
            true => node.get_mut("data"),
            false => Some(node),
        };
        let Some(Json::Object(config)) = config else { continue };
        let kind = config.get("type").and_then(Json::as_str).unwrap_or_default();
        if !MODEL_NODE_KINDS.contains(&kind) {
            continue;
        }
        let model = config.entry("model").or_insert_with(|| Json::Object(serde_json::Map::new()));
        if let Json::Object(model) = model {
            model.insert("provider".into(), Json::String(provider.registry_name().to_owned()));
            model.insert("name".into(), Json::String(name.clone()));
        }
    }
    serde_saphyr::to_string(&document)
        .map_err(|error| AppError::Internal(format!("could not write {what} back as YAML: {error}")))
}

/// The workflow file `name` of `folder` (`.yaml`, `.yml` or `.json`), if there is one.
fn workflow_file(folder: &Path, name: &str) -> Option<PathBuf> {
    if !graphrt_core::nodes::workflow::is_workflow_name(name) {
        return None;
    }
    ["yaml", "yml", "json"]
        .iter()
        .map(|extension| folder.join(format!("{name}.{extension}")))
        .find(|path| path.is_file())
}

/// The files the workflows named, by kind (relative to the project folder).
#[derive(Default)]
struct ReadFiles {
    prompt: BTreeSet<String>,
    sql: BTreeSet<String>,
    config: BTreeSet<String>,
}

/// The workflow at `path` with its prompt and SQL files read in, as YAML text (the file's own
/// text, comments kept, when it names none). Records every file read in `hashed`.
fn read_inlined(
    root: &Path,
    path: &Path,
    hashed: &mut BTreeMap<String, Vec<u8>>,
    files: &mut ReadFiles,
) -> AppResult<String> {
    let relative = display_relative(root, path);
    let text = read_limited(root, path, MAX_WORKFLOW_BYTES)?;
    hashed.insert(relative.clone(), text.clone().into_bytes());
    let mut document = parse_yaml(&text, &relative)?;
    let before = document.clone();
    let folder = path.parent().map(Path::to_path_buf).unwrap_or_else(|| root.to_path_buf());
    let mut read_files: Vec<(String, Vec<u8>)> = Vec::new();
    let read = |file: &str| -> Result<String, String> {
        let candidate = folder.join(file);
        let resolved = inside_root(root, &candidate).ok_or_else(|| "it is outside the project folder".to_owned())?;
        let text = read_limited(root, &resolved, MAX_PROMPT_FILE_BYTES).map_err(|error| error.to_string())?;
        Ok(text)
    };
    let problems = graphrt_core::prompt_files::inline(&mut document, Some(&|file: &str| read(file)));
    if let Some(problem) = problems.first() {
        return Err(AppError::InvalidInput(format!("{relative}: {}", problem.message)));
    }
    // The files a message named, hashed with the workflow (read again: `inline` only gives text).
    for file in prompt_file_names(&before) {
        if let Some(resolved) = inside_root(root, &folder.join(&file)) {
            if let Ok(bytes) = std::fs::read(&resolved) {
                read_files.push((display_relative(root, &resolved), bytes));
            }
        }
    }
    for (name, bytes) in read_files {
        files.prompt.insert(name.clone());
        hashed.insert(name, bytes);
    }
    let project_dir = project_dir_of(root, &folder);
    for (name, text) in inline_sql_files(root, &project_dir, &mut document, &relative)? {
        files.sql.insert(name.clone());
        hashed.insert(name, text.into_bytes());
    }
    for (name, bytes) in config_tables(root, &project_dir, &document) {
        files.config.insert(name.clone());
        hashed.insert(name, bytes);
    }
    if document == before {
        return Ok(text);
    }
    serde_saphyr::to_string(&document)
        .map_err(|error| AppError::Internal(format!("could not write {relative} back as YAML: {error}")))
}

/// The folder the duckdb plugin reads relative paths from for the workflow in `folder`: the
/// nearest one with a `graphrt.yaml` at or above it (not above `root`), else `folder`.
pub(super) fn project_dir_of(root: &Path, folder: &Path) -> PathBuf {
    let root = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    for dir in folder.ancestors() {
        if !dir.starts_with(&root) {
            break;
        }
        if super::config::FILE_NAMES.iter().any(|name| dir.join(name).is_file()) {
            return dir.to_path_buf();
        }
    }
    folder.to_path_buf()
}

/// A path the app can resolve itself: relative, written out in full (no `{{...}}` value, no `~`,
/// no glob).
fn is_literal_relative(path: &str) -> bool {
    let path = path.trim();
    !path.is_empty()
        && !path.starts_with('~')
        && !Path::new(path).is_absolute()
        // Absolute on any platform: `/etc/x` and `\\x` have no drive, so Windows calls them relative.
        && !path.starts_with(['/', '\\'])
        && !path.as_bytes().get(1).is_some_and(|colon| *colon == b':')
        && !path.contains("{{")
        && !path.contains(['*', '?', '[', '{'])
}

/// Replaces the `file:` of every `duckdb.query` step (and of its `queries`) that names a `.sql`
/// file of the project by `sql:` with the file's text, like the prompt files. A step that
/// already holds its SQL (`sql:`) is left as it is. Returns the files read (relative to `root`)
/// with their text.
///
/// # Errors
/// `InvalidInput` in plain words for a SQL file that is missing, outside the project folder,
/// empty or too large.
fn inline_sql_files(
    root: &Path,
    project_dir: &Path,
    document: &mut Json,
    workflow: &str,
) -> AppResult<Vec<(String, String)>> {
    let mut read = Vec::new();
    let nodes = document.get_mut("graph").and_then(|graph| graph.get_mut("nodes")).and_then(Json::as_array_mut);
    for node in nodes.into_iter().flatten() {
        let kind = node_config(node).get("type").or_else(|| node.get("type")).and_then(Json::as_str).map(str::to_owned);
        if kind.as_deref() != Some("duckdb.query") {
            continue;
        }
        let config = match node.get("data").is_some_and(Json::is_object) {
            true => node.get_mut("data"),
            false => Some(node),
        };
        let Some(Json::Object(config)) = config else { continue };
        inline_sql_file(root, project_dir, config, workflow, &mut read)?;
        for query in config.get_mut("queries").and_then(Json::as_array_mut).into_iter().flatten() {
            if let Json::Object(query) = query {
                inline_sql_file(root, project_dir, query, workflow, &mut read)?;
            }
        }
    }
    Ok(read)
}

fn inline_sql_file(
    root: &Path,
    project_dir: &Path,
    spec: &mut serde_json::Map<String, Json>,
    workflow: &str,
    read: &mut Vec<(String, String)>,
) -> AppResult<()> {
    if spec.contains_key("sql") {
        return Ok(());
    }
    let Some(file) = spec.get("file").and_then(Json::as_str).map(|file| file.trim().to_owned()) else {
        return Ok(());
    };
    if !is_literal_relative(&file) || !file.to_ascii_lowercase().ends_with(".sql") {
        // The plugin answers for the others (a value from an earlier step, a glob, another type).
        return Ok(());
    }
    let candidate = project_dir.join(&file);
    if !candidate.exists() {
        return Err(AppError::InvalidInput(format!("{workflow}: the SQL file {file} is not in the project folder")));
    }
    let resolved = inside_root(root, &candidate).ok_or_else(|| {
        AppError::InvalidInput(format!("{workflow}: the SQL file {file} is outside the project folder"))
    })?;
    let text = read_limited(root, &resolved, MAX_SQL_FILE_BYTES)?;
    if text.trim().is_empty() {
        return Err(AppError::InvalidInput(format!("{workflow}: the SQL file {file} is empty")));
    }
    spec.remove("file");
    spec.insert("sql".into(), Json::String(text.clone()));
    read.push((display_relative(root, &resolved), text));
    Ok(())
}

/// The fixed lookup tables (`config/*.csv`) `duckdb.query` steps of `document` read as files:
/// the relative path as written, sorted. These are the files an online copy cannot bring along
/// (`serve` does not unpack a bundle's files), unlike SQL, which the app reads into the workflow.
pub fn static_config_tables(document: &Json) -> Vec<String> {
    let mut found = BTreeSet::new();
    for node in nodes(document) {
        let config = node_config(node);
        if config.get("type").or_else(|| node.get("type")).and_then(Json::as_str) != Some("duckdb.query") {
            continue;
        }
        let tables = config.get("tables").and_then(Json::as_object).into_iter().flatten();
        for (_, spec) in tables {
            let path = match spec {
                Json::String(path) => Some(path.as_str()),
                Json::Object(spec) => spec.get("path").and_then(Json::as_str),
                _ => None,
            };
            let Some(path) = path.map(str::trim).filter(|path| is_literal_relative(path)) else { continue };
            // Split on both separators: the text means the same on every platform.
            let mut folders: Vec<&str> = path.split(['/', '\\']).collect();
            folders.pop();
            let in_config_folder = folders.contains(&"config");
            if in_config_folder && path.to_ascii_lowercase().ends_with(".csv") {
                found.insert(path.to_owned());
            }
        }
    }
    found.into_iter().collect()
}

/// The lookup tables of [`static_config_tables`] that are in the project folder, with their
/// bytes (for the fingerprint). A missing, outside or too large one is skipped: the plugin says
/// so when the step runs.
fn config_tables(root: &Path, project_dir: &Path, document: &Json) -> Vec<(String, Vec<u8>)> {
    let mut tables = Vec::new();
    for path in static_config_tables(document) {
        let Some(resolved) = inside_root(root, &project_dir.join(&path)) else { continue };
        let fits = std::fs::metadata(&resolved).is_ok_and(|meta| meta.is_file() && meta.len() <= MAX_CONFIG_FILE_BYTES);
        if !fits {
            continue;
        }
        if let Ok(bytes) = std::fs::read(&resolved) {
            tables.push((display_relative(root, &resolved), bytes));
        }
    }
    tables
}

/// The `file` of every prompt message of `document`.
fn prompt_file_names(document: &Json) -> Vec<String> {
    let mut names = Vec::new();
    for node in nodes(document) {
        let config = node_config(node);
        let messages: Vec<&Json> = match config.get("prompt_template") {
            Some(Json::Array(messages)) => messages.iter().collect(),
            Some(message @ Json::Object(_)) => vec![message],
            _ => Vec::new(),
        };
        names.extend(messages.into_iter().filter_map(|message| message.get("file")?.as_str().map(str::to_owned)));
    }
    names
}

/// The workflows `document` runs: `workflow` nodes and the `workflow` of `agent` subagents.
pub fn called_workflows(document: &Json) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let mut add = |name: &str| {
        if !names.iter().any(|known| known == name) {
            names.push(name.to_owned());
        }
    };
    for node in nodes(document) {
        let config = node_config(node);
        match config.get("type").or_else(|| node.get("type")).and_then(Json::as_str) {
            Some("workflow") => {
                if let Some(name) = config.get("workflow").and_then(Json::as_str) {
                    add(name);
                }
            }
            Some("agent") => {
                let entries = config.get("subagents").and_then(Json::as_array).into_iter().flatten();
                for name in entries.filter_map(|entry| entry.get("workflow").and_then(Json::as_str)) {
                    add(name);
                }
            }
            _ => {}
        }
    }
    names
}

fn nodes(document: &Json) -> impl Iterator<Item = &Json> {
    document.get("graph").and_then(|graph| graph.get("nodes")).and_then(Json::as_array).into_iter().flatten()
}

/// A node's settings: next to `id` and `type`, or under `data`.
fn node_config(node: &Json) -> &Json {
    node.get("data").filter(|data| data.is_object()).unwrap_or(node)
}

fn parse_yaml(text: &str, what: &str) -> AppResult<Json> {
    serde_saphyr::from_str::<Json>(text)
        .map_err(|error| AppError::InvalidInput(format!("{what} is not a valid workflow file: {error}")))
}

fn read_document(path: &Path) -> AppResult<Json> {
    let size = std::fs::metadata(path).map(|metadata| metadata.len()).unwrap_or(u64::MAX);
    if size > MAX_WORKFLOW_BYTES {
        return Err(AppError::InvalidInput("too large".into()));
    }
    let text = std::fs::read_to_string(path).map_err(|error| AppError::InvalidInput(error.to_string()))?;
    parse_yaml(&text, &path.display().to_string())
}

/// The text of a file inside `root` of at most `limit` bytes.
fn read_limited(root: &Path, path: &Path, limit: u64) -> AppResult<String> {
    let size = std::fs::metadata(path).map_err(|error| unreadable(root, path, &error))?.len();
    if size > limit {
        return Err(AppError::InvalidInput(format!(
            "{} is larger than {} KB",
            display_relative(root, path),
            limit / 1024
        )));
    }
    std::fs::read_to_string(path).map_err(|error| unreadable(root, path, &error))
}

fn unreadable(root: &Path, path: &Path, error: &std::io::Error) -> AppError {
    match error.kind() {
        std::io::ErrorKind::NotFound => {
            AppError::InvalidInput(format!("{} is not in the project folder", display_relative(root, path)))
        }
        _ => AppError::InvalidInput(format!("{} could not be read ({error})", display_relative(root, path))),
    }
}

/// `path` resolved (links followed), when it is inside `root`.
fn inside_root(root: &Path, path: &Path) -> Option<PathBuf> {
    let root = std::fs::canonicalize(root).ok()?;
    let resolved = std::fs::canonicalize(path).ok()?;
    resolved.starts_with(&root).then_some(resolved)
}

/// `path` relative to `root` with `/` separators (the path itself when it is elsewhere).
pub fn display_relative(root: &Path, path: &Path) -> String {
    let root = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let resolved = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    match resolved.strip_prefix(&root) {
        Ok(relative) if relative.as_os_str().is_empty() => ".".to_owned(),
        Ok(relative) => relative
            .components()
            .filter_map(|component| match component {
                Component::Normal(part) => Some(part.to_string_lossy().into_owned()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("/"),
        Err(_) => path.display().to_string(),
    }
}

fn fingerprint(hashed: &BTreeMap<String, Vec<u8>>) -> String {
    let mut hasher = Sha256::new();
    for (name, bytes) in hashed {
        // Lengths first, so no two file sets hash the same text.
        hasher.update((name.len() as u64).to_le_bytes());
        hasher.update(name.as_bytes());
        hasher.update((bytes.len() as u64).to_le_bytes());
        hasher.update(bytes);
    }
    hasher.finalize().iter().map(|byte| format!("{byte:02x}")).collect()
}

fn is_workflow_extension(path: &Path) -> bool {
    matches!(path.extension().and_then(|extension| extension.to_str()), Some("yaml" | "yml" | "json"))
}

fn is_project_config(path: &Path) -> bool {
    path.file_name().and_then(|name| name.to_str()).is_some_and(|name| super::config::FILE_NAMES.contains(&name))
}

fn file_stem(path: &Path) -> String {
    path.file_stem().map(|stem| stem.to_string_lossy().into_owned()).unwrap_or_default()
}

fn text_field(document: &Json, key: &str) -> Option<String> {
    document.get(key).and_then(Json::as_str).map(str::trim).filter(|text| !text.is_empty()).map(str::to_owned)
}
