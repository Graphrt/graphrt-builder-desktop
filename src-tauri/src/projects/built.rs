//! The project folder of an agent the builder made: long SQL and long instructions in files
//! (`metrics/*.sql`, `rules/*.md`) next to the workflow, the layout of a project made with the
//! `graphrt` CLI and of one that Import reads, so it can be run with `graphrt run`, exported and
//! imported again.
//!
//! The agent's stored document stays the one a run reads (the same document with the files
//! read in, as for any imported project); the folder is its mirror:
//!
//! - **Made once**: after a build, [`attach`] splits the document ([`config_split`]) and writes
//!   the folder to `<app data>/projects/built/<agent id>/`. An agent with nothing worth a file
//!   stays one document and gets no folder.
//! - **Kept in step**: before a run, [`prepare`] looks at the agent. When a version was saved in
//!   the app since (a chat change, the Nodes view, Restore), the folder is written again from
//!   it. When the folder changed on disk, its files are read into a new version ("Updated from
//!   the project folder"), as for an imported project.
//! - **Shown**: [`files`] and [`read_file`] give the Source tab the files of the current
//!   version, rendered from the document, never read from the disk.
//!
//! Runs of these agents do not use the project's `sys.workflow_dir` and settings: they keep
//! the agent's own workspace for the files they read and write, like every agent made in the
//! app (see `engine::run_folders`).

use std::collections::BTreeMap;
use std::path::Path;

use serde::Serialize;
use serde_json::Value as Json;

use super::extras;
use super::store::{self, ProjectRecord};
use super::{workflows, UPDATED_FROM_FOLDER};
use crate::agent_builder::config_split::{self, folder, paths, Layout, PathMap};
use crate::error::{AppError, AppResult};
use crate::storage::models::Agent;
use crate::storage::Database;

/// Folder, under `<app data>/projects`, of the projects the builder made (one per agent).
pub const BUILT_PROJECTS_DIR: &str = "built";
/// Agent setting key of the [`PathMap`].
const PATHS_KEY: &str = "built_paths";
/// Agent setting key of the text of `config/markets.csv` the builder made (what the folder gets when it has no file yet).
const MARKETS_KEY: &str = "markets_csv";
const SETTINGS_KEY: &str = "settings_csv";
const CONFIG_FILE: &str = "graphrt.yaml";
const README_FILE: &str = "README.md";

const CONFIG_TEXT: &str = "# A Graphrt project made by the builder in Graphrt Desktop.\n\
# Run it with: graphrt run workflows/<name>.yaml\nrun:\n  timeout_ms: 900000\n";

/// A file of the project, for the Source tab.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectFile {
    /// Relative to the project folder, `/`-separated.
    pub path: String,
    pub kind: FileGroup,
    pub bytes: usize,
    /// Identifies the text, so a save made on an older text is refused ([`save_file`]).
    pub hash: String,
    /// Whether the Source tab may change it: SQL and instructions only.
    pub editable: bool,
}

/// A short fingerprint of a file's text.
pub(crate) fn hash_of(text: &str) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(text.as_bytes()).iter().take(8).map(|byte| format!("{byte:02x}")).collect()
}

/// What a file is, for the order and the label in the tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum FileGroup {
    Workflow,
    Sql,
    Rules,
    Project,
}

fn group_of(path: &str) -> FileGroup {
    match path.split('/').next() {
        Some(config_split::WORKFLOW_DIR) => FileGroup::Workflow,
        Some(config_split::SQL_DIR) => FileGroup::Sql,
        Some(config_split::RULES_DIR) => FileGroup::Rules,
        _ => FileGroup::Project,
    }
}

/// What a folder holds for one version of an agent.
#[derive(Debug, Clone, PartialEq)]
struct Rendered {
    layout: Layout,
    /// The main workflow's path.
    main: String,
    /// Every file of the folder by path.
    files: BTreeMap<String, String>,
    path_map: PathMap,
}

fn invalid(error: impl std::fmt::Display) -> AppError {
    AppError::InvalidInput(error.to_string())
}

/// The files of the folder for `flow_yaml` (the agent's document), split as `previous` says.
fn render(flow_yaml: &str, name: &str, previous: &PathMap, main: Option<&str>) -> AppResult<Rendered> {
    let document: Json = serde_saphyr::from_str(flow_yaml).map_err(invalid)?;
    let split = config_split::split(&document, previous).map_err(invalid)?;
    let main =
        main.map(str::to_owned).unwrap_or_else(|| format!("{}/{}.yaml", config_split::WORKFLOW_DIR, paths::slug(name)));
    let main_text = serde_saphyr::to_string(&split.document).map_err(invalid)?;
    let mut files = split.files;
    files.insert(main.clone(), main_text);
    files.insert(CONFIG_FILE.to_owned(), CONFIG_TEXT.to_owned());
    files.insert(README_FILE.to_owned(), readme(name, &main));
    Ok(Rendered { layout: split.layout, main, files, path_map: split.path_map })
}

fn readme(name: &str, main: &str) -> String {
    format!(
        "# {name}\n\nMade by the builder in Graphrt Desktop. The workflow is `{main}`; long SQL is in `metrics/` and \
         instructions for the model are in `rules/`. Edit those files without touching the steps.\n\nRun it with \
         `graphrt run {main}`.\n\nThe SQL may name your clients. No example data is in this folder.\n"
    )
}

/// The paths a rendering owns: what [`write_files`](folder::write_files) may remove later.
fn owned(map: &PathMap, main: &str) -> Vec<String> {
    let mut paths: Vec<String> = map.0.values().cloned().collect();
    paths.extend([main.to_owned(), CONFIG_FILE.to_owned(), README_FILE.to_owned()]);
    paths
}

fn load_map(db: &Database, agent_id: &str) -> AppResult<PathMap> {
    match db.get_agent_setting(agent_id, PATHS_KEY)? {
        Some(value) => Ok(serde_json::from_value(value).unwrap_or_default()),
        None => Ok(PathMap::default()),
    }
}

fn save_map(db: &Database, agent_id: &str, map: &PathMap) -> AppResult<()> {
    db.set_agent_setting(agent_id, PATHS_KEY, &serde_json::to_value(map)?)
}

fn write(root: &Path, rendered: &Rendered, previous: &[String]) -> AppResult<()> {
    folder::write_files(root, &rendered.files, previous).map_err(invalid)
}

/// The same workflow, as graphrt reads it from the folder: used to prove the folder says what
/// the agent says before anything depends on it.
fn read_back(root: &Path, main: &str) -> AppResult<workflows::ReadProject> {
    workflows::read_project(root, main, Some(&root.join(CONFIG_FILE)), None)
}

fn same_document(left: &str, right: &str) -> bool {
    match (serde_saphyr::from_str::<Json>(left), serde_saphyr::from_str::<Json>(right)) {
        (Ok(left), Ok(right)) => left == right,
        _ => false,
    }
}

/// Makes the folder of a new agent when its document has something worth a file; `None` when it
/// stays one document. The paths of the files made (SQL and instructions) come back for the
/// builder's reply.
///
/// # Errors
/// Storage and disk errors; the caller keeps the one document (nothing is left half-made).
pub fn attach(db: &Database, data_dir: &Path, agent: &Agent) -> AppResult<Option<Vec<String>>> {
    let rendered = render(&agent.flow_yaml, &agent.name, &PathMap::default(), None)?;
    // A document that reads `config/markets.csv` needs its folder whatever its size: the file is next to the workflow.
    if rendered.layout == Layout::Single
        && !crate::agent_builder::markets::reads_file(&agent.flow_yaml)
        && !crate::agent_builder::settings_table::reads_file(&agent.flow_yaml)
    {
        return Ok(None);
    }
    let root = data_dir.join("projects").join(BUILT_PROJECTS_DIR).join(&agent.id);
    let made = (|| -> AppResult<Option<Vec<String>>> {
        std::fs::create_dir_all(&root).map_err(invalid)?;
        let root = std::fs::canonicalize(&root).map_err(invalid)?;
        write(&root, &rendered, &[])?;
        write_markets_once(db, agent, &root);
        // A report also gets a test and the recipe to run it elsewhere, once (a hand edit is never overwritten).
        extras::write_once(
            &root,
            &extras::files_for(&agent.flow_yaml, &agent.name, &rendered.main, &paths::slug(&agent.name)),
        );
        let read = read_back(&root, &rendered.main)?;
        if !same_document(&read.main_yaml, &agent.flow_yaml) {
            log::warn!(
                "agent {}: its project folder does not read back as its document, kept as one document",
                agent.id
            );
            return Ok(None);
        }
        let record = ProjectRecord {
            folder: root,
            main: rendered.main.clone(),
            fingerprint: read.fingerprint.clone(),
            read_at: crate::storage::now_rfc3339(),
            budgets: store::Budgets::default(),
            copies: [(agent.current_version, read.fingerprint)].into(),
            built: true,
        };
        store::save(db, &agent.id, &record)?;
        save_map(db, &agent.id, &rendered.path_map)?;
        Ok(Some(rendered.path_map.0.values().cloned().collect()))
    })();
    // Nothing of a failed or refused folder stays.
    if !matches!(made, Ok(Some(_))) {
        let _ = std::fs::remove_dir_all(&root);
    }
    made
}

/// Removes the project folder of a deleted agent. Nothing is removed for an id that is not a plain
/// name (never a path), and a folder that is not there is not an error.
///
/// # Errors
/// The disk error when the folder cannot be removed.
pub fn forget(data_dir: &Path, agent_id: &str) -> std::io::Result<()> {
    let plain = !agent_id.is_empty() && agent_id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if !plain {
        return Ok(());
    }
    match std::fs::remove_dir_all(data_dir.join("projects").join(BUILT_PROJECTS_DIR).join(agent_id)) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Before a run of the built agent `agent`: keeps the folder and the agent in step (see the
/// module docs) and gives back the agent as it is to run. Never stops a run: a folder that
/// cannot be read or written is logged and the saved version runs, which is complete by itself.
pub fn prepare(db: &Database, agent: Agent, mut record: ProjectRecord) -> Agent {
    match keep_in_step(db, &agent, &mut record) {
        Ok(Some(updated)) => updated,
        Ok(None) => agent,
        Err(error) => {
            log::warn!("agent {}: the project folder could not be kept in step: {error}", agent.id);
            agent
        }
    }
}

/// One folder at a time is read or written, so a run starting while a chat change is written
/// never reads half of it.
static FOLDER_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub(super) fn locked() -> std::sync::MutexGuard<'static, ()> {
    // A panic while holding the lock leaves nothing half-written that the next reader cannot see.
    FOLDER_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn keep_in_step(db: &Database, agent: &Agent, record: &mut ProjectRecord) -> AppResult<Option<Agent>> {
    let _guard = locked();
    if !record.folder.is_dir() {
        log::warn!("agent {}: its project folder is gone, the saved version runs", agent.id);
        return Ok(None);
    }
    // The folder may have been edited by hand: it wins, and a changed file becomes a new version.
    let read = read_back(&record.folder, &record.main)?;
    if read.fingerprint != record.fingerprint {
        let updated = db.update_agent_flow(&agent.id, &read.main_yaml, UPDATED_FROM_FOLDER)?;
        record.copies.insert(updated.current_version, read.fingerprint.clone());
        record.fingerprint = read.fingerprint;
        record.read_at = crate::storage::now_rfc3339();
        store::save(db, &agent.id, record)?;
        log::info!("agent {}: project folder changed, saved as version {}", agent.id, updated.current_version);
        return Ok(Some(updated));
    }
    let known = record.copies.keys().next_back().copied().unwrap_or(0);
    if agent.current_version > known {
        // Saved in the app since the folder was written: the folder follows.
        write_current(db, agent, record)?;
    }
    Ok(None)
}

/// Writes the files of the agent's current version to the folder and records what the folder
/// holds now. The caller holds the folder lock.
fn write_current(db: &Database, agent: &Agent, record: &mut ProjectRecord) -> AppResult<()> {
    let previous = load_map(db, &agent.id)?;
    let rendered = render(&agent.flow_yaml, &agent.name, &previous, Some(&record.main))?;
    write(&record.folder, &rendered, &owned(&previous, &record.main))?;
    write_markets_once(db, agent, &record.folder);
    let read = read_back(&record.folder, &record.main)?;
    record.copies.insert(agent.current_version, read.fingerprint.clone());
    record.fingerprint = read.fingerprint;
    record.read_at = crate::storage::now_rfc3339();
    store::save(db, &agent.id, record)?;
    save_map(db, &agent.id, &rendered.path_map)
}

/// Writes `config/markets.csv` and `config/settings.csv` of the agent when its document reads them and the folder has
/// no such file yet (a file the person edited is never overwritten). A failure is logged: the report then flags the
/// markets with no rate.
fn write_markets_once(db: &Database, agent: &Agent, root: &Path) {
    use crate::agent_builder::{markets, settings_table};
    for (path, key, reads) in [
        (markets::PATH, MARKETS_KEY, markets::reads_file(&agent.flow_yaml)),
        (settings_table::PATH, SETTINGS_KEY, settings_table::reads_file(&agent.flow_yaml)),
    ] {
        if !reads || root.join(path).exists() {
            continue;
        }
        let Ok(Some(Json::String(text))) = db.get_agent_setting(&agent.id, key) else { continue };
        extras::write_once(root, &[(path.to_owned(), text)]);
    }
}

/// The text of `config/markets.csv` a run of the agent reads: the file of its project folder (the person's own edits
/// included), else the text the builder made. `None` when the agent has neither. The test runs and the check against
/// the request put it in their own work folder, as a real run has it in the agent's workspace.
///
/// # Errors
/// Storage errors; a file that cannot be read counts as none.
pub fn rates_text(db: &Database, agent_id: &str) -> AppResult<Option<String>> {
    config_text(db, agent_id, crate::agent_builder::markets::PATH, MARKETS_KEY)
}

/// [`rates_text`] for `config/settings.csv`, the table of the numbers, addresses and rules the person may change.
///
/// # Errors
/// Storage errors; a file that cannot be read counts as none.
pub fn settings_text(db: &Database, agent_id: &str) -> AppResult<Option<String>> {
    config_text(db, agent_id, crate::agent_builder::settings_table::PATH, SETTINGS_KEY)
}

/// The files of the app's own tables an agent's document reads (`config/markets.csv`, `config/settings.csv`) with the text
/// each has: the file of the project folder (the person's edits included), else the text the builder kept. What a run puts
/// in the agent's workspace before it starts, and what the check against the request puts in its own. A table the document
/// does not read, or the agent has none of, is not listed; a read that fails is logged and not listed.
pub fn config_files_of(db: &Database, agent_id: &str, flow_yaml: &str) -> Vec<(&'static str, String)> {
    use crate::agent_builder::{markets, settings_table};
    let mut files = Vec::new();
    for (path, reads) in
        [(markets::PATH, markets::reads_file(flow_yaml)), (settings_table::PATH, settings_table::reads_file(flow_yaml))]
    {
        if !reads {
            continue;
        }
        let found = if path == markets::PATH { rates_text(db, agent_id) } else { settings_text(db, agent_id) };
        match found {
            Ok(Some(text)) => files.push((path, text)),
            Ok(None) => {}
            Err(error) => log::warn!("the file {path} of agent {agent_id} could not be read: {error}"),
        }
    }
    files
}

fn config_text(db: &Database, agent_id: &str, path: &str, key: &str) -> AppResult<Option<String>> {
    if let Some(folder) = project_folder(db, agent_id)? {
        if let Ok(text) = std::fs::read_to_string(folder.join(path)) {
            return Ok(Some(text));
        }
    }
    Ok(match db.get_agent_setting(agent_id, key)? {
        Some(Json::String(text)) => Some(text),
        _ => None,
    })
}

/// Keeps the text of `config/markets.csv` the builder made for the agent, and (when the agent has a folder) writes it
/// there, replacing the file: the person gave new rates in a message. The folder's record is refreshed so the file is
/// not taken for a hand edit.
///
/// # Errors
/// Storage and disk errors.
pub fn save_markets(db: &Database, agent_id: &str, csv: &str) -> AppResult<()> {
    save_config(db, agent_id, crate::agent_builder::markets::PATH, MARKETS_KEY, csv)
}

/// [`save_markets`] for `config/settings.csv`.
///
/// # Errors
/// Storage and disk errors.
pub fn save_settings(db: &Database, agent_id: &str, csv: &str) -> AppResult<()> {
    save_config(db, agent_id, crate::agent_builder::settings_table::PATH, SETTINGS_KEY, csv)
}

fn save_config(db: &Database, agent_id: &str, path: &str, key: &str, csv: &str) -> AppResult<()> {
    db.set_agent_setting(agent_id, key, &Json::String(csv.to_owned()))?;
    let Some(mut record) = built_record(db, agent_id)? else { return Ok(()) };
    let _guard = locked();
    if !record.folder.is_dir() {
        return Ok(());
    }
    let target = record.folder.join(path);
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).map_err(invalid)?;
    }
    std::fs::write(&target, csv).map_err(invalid)?;
    let read = read_back(&record.folder, &record.main)?;
    let agent = db.get_agent(agent_id)?;
    record.copies.insert(agent.current_version, read.fingerprint.clone());
    record.fingerprint = read.fingerprint;
    record.read_at = crate::storage::now_rfc3339();
    store::save(db, agent_id, &record)
}

/// What happened to the folder when a new version was saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sync {
    /// Not a built agent: nothing to do.
    NotBuilt,
    /// The folder says what the new version says.
    Written,
    /// A file of the folder changed while the version was made: the folder was left as it is,
    /// and the edit becomes the next version when the agent runs next.
    Conflict,
    /// The folder is gone or could not be written: the saved version is complete by itself.
    Skipped,
}

/// Right after a version of `agent` was saved in the app (a chat change, Restore): writes it to the
/// folder. Never fails the save. A folder edited since it was last in step is not overwritten (the
/// person's edit is kept, [`Sync::Conflict`]).
pub fn sync_after_save(db: &Database, agent: &Agent) -> Sync {
    let record = match built_record(db, &agent.id) {
        Ok(Some(record)) => record,
        Ok(None) => return Sync::NotBuilt,
        Err(error) => {
            log::warn!("agent {}: its project record could not be read: {error}", agent.id);
            return Sync::Skipped;
        }
    };
    let mut record = record;
    let _guard = locked();
    if !record.folder.is_dir() {
        return Sync::Skipped;
    }
    let outcome = read_back(&record.folder, &record.main).and_then(|read| {
        if read.fingerprint != record.fingerprint {
            return Ok(Sync::Conflict);
        }
        write_current(db, agent, &mut record).map(|()| Sync::Written)
    });
    outcome.unwrap_or_else(|error| {
        log::warn!("agent {}: the project folder could not be written: {error}", agent.id);
        Sync::Skipped
    })
}

/// What a save from the Source tab did.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedFile {
    pub agent: Agent,
    /// Something to tell the person: the project folder was not written because a file in it
    /// changed meanwhile.
    pub note: Option<String>,
}

/// What asking an agent to be split into files did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Conversion {
    /// The project folder was made; these are its SQL and instruction files.
    Split(Vec<String>),
    /// Nothing is long enough to be worth a file: the agent stays one document.
    NothingToSplit,
    /// The agent has a project folder already (built, or imported from one).
    AlreadyAProject,
}

/// Gives an agent that is one document a project folder, as a new build would (no new version: the
/// document does not change). [`detach`] undoes it.
///
/// # Errors
/// Storage and disk errors; the agent is left one document.
pub fn convert(db: &Database, data_dir: &Path, agent: &Agent) -> AppResult<Conversion> {
    if store::load(db, &agent.id)?.is_some() {
        return Ok(Conversion::AlreadyAProject);
    }
    Ok(match attach(db, data_dir, agent)? {
        Some(files) => Conversion::Split(files),
        None => Conversion::NothingToSplit,
    })
}

/// Takes the project folder of a built agent away again: the agent is one document as before (the
/// document never changed). `false` for an agent that has none, or an imported one (its folder is
/// the person's).
///
/// # Errors
/// Storage and disk errors.
pub fn detach(db: &Database, data_dir: &Path, agent_id: &str) -> AppResult<bool> {
    let _guard = locked();
    if built_record(db, agent_id)?.is_none() {
        return Ok(false);
    }
    db.delete_agent_setting(agent_id, store::RECORD_KEY)?;
    db.delete_agent_setting(agent_id, PATHS_KEY)?;
    forget(data_dir, agent_id).map_err(invalid)?;
    Ok(true)
}

/// Saves a new text of one SQL or instruction file of a built agent as a new version.
///
/// `base_version` is the version the person was looking at and `expected_hash` the hash of the
/// text they started from ([`ProjectFile::hash`]): the save is refused when the agent moved on
/// (a chat change, another save) or the text changed, so nobody overwrites what they did not see.
/// It is also refused while the builder is changing this agent. The new document is checked like
/// any other (graphrt must be able to compile it).
///
/// # Errors
/// `BuilderBusy`, `VersionConflict`, `InvalidInput` in plain words (not a built agent, not an
/// editable file, a changed text, an empty or too large text, a document graphrt refuses).
pub fn save_file(
    db: &Database,
    agent_id: &str,
    path: &str,
    text: &str,
    expected_hash: &str,
    base_version: i64,
) -> AppResult<SavedFile> {
    if crate::agent_builder::edit_lock::is_builder_editing(agent_id) {
        return Err(AppError::BuilderBusy);
    }
    built_record(db, agent_id)?
        .ok_or_else(|| AppError::InvalidInput("this agent is one document, it has no files".into()))?;
    let agent = db.get_agent(agent_id)?;
    let kind = match group_of(path) {
        FileGroup::Sql => config_split::FileKind::Sql,
        FileGroup::Rules => config_split::FileKind::Rule,
        _ => return Err(AppError::InvalidInput("only SQL and instruction files can be changed here".into())),
    };
    let map = load_map(db, agent_id)?;
    let document: Json = serde_saphyr::from_str(&agent.flow_yaml).map_err(invalid)?;
    let split = config_split::split(&document, &map).map_err(invalid)?;
    let current = split.files.get(path).ok_or_else(|| AppError::InvalidInput("this agent has no such file".into()))?;
    if hash_of(current) != expected_hash {
        return Err(AppError::InvalidInput(
            "this file changed since you opened it: close it and open it again to see the new text".into(),
        ));
    }
    let max = match kind {
        config_split::FileKind::Sql => config_split::LIMITS.sql_bytes,
        config_split::FileKind::Rule => config_split::LIMITS.rule_bytes,
    };
    if text.trim().is_empty() || text.contains('\0') {
        return Err(AppError::InvalidInput("a file cannot be empty".into()));
    }
    if text.len() > max {
        return Err(AppError::InvalidInput(format!("a file of this kind may hold at most {} KB", max / 1024)));
    }
    if kind == config_split::FileKind::Rule && text.contains("<!--") {
        return Err(AppError::InvalidInput(
            "a comment (<!-- -->) would be dropped when the agent runs: leave it out".into(),
        ));
    }
    let mut files = split.files.clone();
    files.insert(path.to_owned(), text.to_owned());
    let joined = config_split::join(&split.document, &files).map_err(invalid)?;
    let flow_yaml = serde_saphyr::to_string(&joined).map_err(invalid)?;
    crate::flow::compile_draft(&flow_yaml)?;
    let updated = db.update_agent_flow_from_version(
        agent_id,
        base_version,
        &flow_yaml,
        &format!("Edited {path} in the Source tab"),
    )?;
    let note = match sync_after_save(db, &updated) {
        Sync::Conflict => Some(
            "A file in the project folder was changed on disk at the same time, so the folder was not written. \
             Your edit is saved as a version; the folder's own change is read the next time the agent runs."
                .to_owned(),
        ),
        _ => None,
    };
    Ok(SavedFile { agent: updated, note })
}

/// The files of an agent's project as Export and Push to GitHub hand them out: every file of the
/// folder by path, without example data (see [`export_zip`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportedProject {
    /// The folder the zip puts the files under, from the agent's name.
    pub folder_name: String,
    /// Path (relative to the project folder, `/`-separated) to text.
    pub files: BTreeMap<String, String>,
}

/// The project of the current version of an agent the builder made. The one place that decides
/// what leaves the app, so the zip and the GitHub push can never differ.
///
/// # Errors
/// `InvalidInput` for an agent that is one document; storage errors.
pub fn export_files(db: &Database, agent_id: &str) -> AppResult<ExportedProject> {
    let rendered = current_rendering(db, agent_id)?
        .ok_or_else(|| AppError::InvalidInput("this agent is one document, it has no project to export".into()))?;
    let agent = db.get_agent(agent_id)?;
    Ok(ExportedProject { folder_name: paths::slug(&agent.name), files: rendered.files })
}

/// Writes the project of a built agent as a zip at `destination` (a `.zip` is added when the name
/// has none): everything in the folder, under one folder named after the agent, so Import reads
/// it again. The zip holds no example data, only the workflow, SQL and instruction files.
///
/// # Errors
/// `InvalidInput` for an agent that is one document or a destination that cannot be written.
pub fn export_zip(db: &Database, agent_id: &str, destination: &Path) -> AppResult<std::path::PathBuf> {
    use std::io::Write as _;
    let ExportedProject { folder_name: top, files } = export_files(db, agent_id)?;
    if destination.is_dir() {
        return Err(AppError::InvalidInput("choose a file name for the zip, not a folder".into()));
    }
    let mut target = destination.to_path_buf();
    if target.extension().is_none_or(|extension| !extension.eq_ignore_ascii_case("zip")) {
        target.as_mut_os_string().push(".zip");
    }
    if target.is_dir() {
        return Err(AppError::InvalidInput("choose a file name for the zip, not a folder".into()));
    }
    let staged = target.with_extension("zip.part");
    let written = (|| -> std::io::Result<()> {
        let file = std::fs::File::create(&staged)?;
        let mut zip = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for (path, text) in &files {
            zip.start_file(format!("{top}/{path}"), options).map_err(std::io::Error::other)?;
            zip.write_all(text.as_bytes())?;
        }
        zip.finish().map_err(std::io::Error::other)?.sync_all()
    })();
    if let Err(error) = written {
        let _ = std::fs::remove_file(&staged);
        return Err(AppError::InvalidInput(format!("could not write the zip: {error}")));
    }
    std::fs::rename(&staged, &target).map_err(|error| {
        let _ = std::fs::remove_file(&staged);
        AppError::InvalidInput(format!("could not write the zip: {error}"))
    })?;
    Ok(target)
}

/// A file of the project a change touched.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangedFile {
    pub path: String,
    pub change: FileChange,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FileChange {
    Added,
    Changed,
    Removed,
}

/// The files of the project that `new_flow_yaml` changes compared with the agent's current
/// version, SQL and instructions first. `None` for an agent that is one document. Pure: nothing is
/// written. The project's own files (`graphrt.yaml`, README) are not listed.
///
/// # Errors
/// Storage errors; a document that cannot be split.
pub fn changed_files(db: &Database, agent_id: &str, new_flow_yaml: &str) -> AppResult<Option<Vec<ChangedFile>>> {
    let Some(record) = built_record(db, agent_id)? else { return Ok(None) };
    let agent = db.get_agent(agent_id)?;
    let map = load_map(db, agent_id)?;
    let before = render(&agent.flow_yaml, &agent.name, &map, Some(&record.main))?;
    let after = render(new_flow_yaml, &agent.name, &map, Some(&record.main))?;
    let mut changed = Vec::new();
    for (path, text) in &after.files {
        match before.files.get(path) {
            None => changed.push(ChangedFile { path: path.clone(), change: FileChange::Added }),
            Some(old) if !same_content(path, old, text) => {
                changed.push(ChangedFile { path: path.clone(), change: FileChange::Changed });
            }
            Some(_) => {}
        }
    }
    for path in before.files.keys().filter(|path| !after.files.contains_key(*path)) {
        changed.push(ChangedFile { path: path.clone(), change: FileChange::Removed });
    }
    changed.retain(|file| group_of(&file.path) != FileGroup::Project);
    changed.sort_by(|left, right| (group_of(&left.path), &left.path).cmp(&(group_of(&right.path), &right.path)));
    Ok(Some(changed))
}

/// Whether two texts of the file at `path` say the same: a revision that only moves line breaks or
/// spaces (the model writes a query on four lines where it was on one) changed nothing the person
/// reads as a change. A workflow is compared as the document it holds, SQL by its words, an
/// instruction file by its lines; any other file is compared exactly.
fn same_content(path: &str, old: &str, new: &str) -> bool {
    if old == new {
        return true;
    }
    let extension = path.rsplit('.').next().unwrap_or_default();
    match extension {
        "yaml" | "yml" => {
            match (serde_saphyr::from_str::<serde_json::Value>(old), serde_saphyr::from_str::<serde_json::Value>(new)) {
                (Ok(old), Ok(new)) => old == new,
                _ => false,
            }
        }
        "sql" => old.split_whitespace().eq(new.split_whitespace()),
        "md" => {
            let lines = |text: &str| text.lines().map(|line| line.trim_end().to_owned()).collect::<Vec<_>>().join("\n");
            lines(old).trim() == lines(new).trim()
        }
        _ => false,
    }
}

/// Most bytes of a project's document a chat change sends to the model at once.
pub const MAX_CHAT_DOCUMENT_BYTES: usize = 120 * 1024;

/// For a project agent whose document is too large to send to the model: the project folder to
/// edit instead. `None` for any other agent or a document that fits.
pub fn too_large_for_chat(db: &Database, agent: &Agent) -> Option<std::path::PathBuf> {
    if agent.flow_yaml.len() <= MAX_CHAT_DOCUMENT_BYTES {
        return None;
    }
    store::load(db, &agent.id).ok().flatten().map(|record| record.folder)
}

/// The record of `agent_id` when it is a built agent.
/// The project folder of a built agent; `None` for an agent that is one document.
///
/// # Errors
/// Storage errors.
pub fn project_folder(db: &Database, agent_id: &str) -> AppResult<Option<std::path::PathBuf>> {
    Ok(built_record(db, agent_id)?.map(|record| record.folder).filter(|folder| folder.is_dir()))
}

/// The workflow path of a built agent inside its folder (`workflows/<name>.yaml`).
///
/// # Errors
/// Storage errors.
pub fn main_workflow(db: &Database, agent_id: &str) -> AppResult<Option<String>> {
    Ok(built_record(db, agent_id)?.map(|record| record.main))
}

fn built_record(db: &Database, agent_id: &str) -> AppResult<Option<ProjectRecord>> {
    Ok(store::load(db, agent_id)?.filter(|record| record.built))
}

fn current_rendering(db: &Database, agent_id: &str) -> AppResult<Option<Rendered>> {
    let Some(record) = built_record(db, agent_id)? else { return Ok(None) };
    let agent = db.get_agent(agent_id)?;
    let map = load_map(db, agent_id)?;
    render(&agent.flow_yaml, &agent.name, &map, Some(&record.main)).map(Some)
}

/// The files of the current version of a built agent for the Source tab: the workflow first,
/// then SQL, instructions and the project's own files. Empty for an agent that is one document.
///
/// # Errors
/// Storage errors.
pub fn files(db: &Database, agent_id: &str) -> AppResult<Vec<ProjectFile>> {
    let Some(rendered) = current_rendering(db, agent_id)? else { return Ok(Vec::new()) };
    let mut list: Vec<ProjectFile> = rendered
        .files
        .iter()
        .map(|(path, text)| {
            let kind = group_of(path);
            ProjectFile {
                path: path.clone(),
                kind,
                bytes: text.len(),
                hash: hash_of(text),
                editable: matches!(kind, FileGroup::Sql | FileGroup::Rules),
            }
        })
        .collect();
    list.sort_by(|left, right| (left.kind, &left.path).cmp(&(right.kind, &right.path)));
    Ok(list)
}

/// The text of one file of the current version of a built agent.
///
/// # Errors
/// `InvalidInput` for an agent that is one document or a path that is not one of its files.
pub fn read_file(db: &Database, agent_id: &str, path: &str) -> AppResult<String> {
    let rendered = current_rendering(db, agent_id)?
        .ok_or_else(|| AppError::InvalidInput("this agent is one document, it has no files".into()))?;
    rendered.files.get(path).cloned().ok_or_else(|| AppError::InvalidInput("this agent has no such file".into()))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {

    #[test]
    fn a_change_of_line_breaks_alone_is_not_a_changed_file() {
        assert!(same_content("metrics/a.sql", "SELECT a,\n  b\nFROM t", "SELECT a, b FROM t"));
        assert!(!same_content("metrics/a.sql", "SELECT a FROM t", "SELECT b FROM t"));
        assert!(same_content("rules/a.md", "One.\nTwo.  \n", "One.\nTwo."));
        assert!(!same_content("rules/a.md", "One.", "Two."));
        // A workflow is the document it holds, not its layout.
        assert!(same_content("workflows/a.yaml", "a: 1\nb: [1, 2]\n", "b:\n  - 1\n  - 2\na: 1\n"));
        assert!(!same_content("workflows/a.yaml", "a: 1\n", "a: 2\n"));
        assert!(!same_content("data/a.csv", "a,b", "a, b"), "any other file is compared exactly");
    }
    use std::path::PathBuf;

    use super::*;
    use crate::storage::models::{AgentKind, NewAgent};

    fn fixture_folder() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("src/agent_builder/config_split/fixtures")
    }

    fn fixture_names() -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(fixture_folder())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    fn make_agent(db: &Database, yaml: &str) -> Agent {
        db.create_agent(NewAgent {
            name: "CRM monthly report".into(),
            kind: AgentKind::Task,
            description: String::new(),
            flow_yaml: yaml.to_owned(),
        })
        .unwrap()
    }

    fn report_yaml() -> String {
        let name = fixture_names().into_iter().find(|name| name.starts_with("p2-eval2-gpt-5-4-mini-t5")).unwrap();
        std::fs::read_to_string(fixture_folder().join(name)).unwrap()
    }

    fn small_yaml() -> String {
        "name: greeter\ngraph:\n  nodes:\n    - id: start\n      type: start\n    - id: hi\n      type: llm\n      \
         prompt_template:\n        - role: system\n          text: Greet the customer.\n  edges: []\n"
            .to_owned()
    }

    fn built(db: &Database, data: &Path) -> Agent {
        let agent = make_agent(db, &report_yaml());
        let files = attach(db, data, &agent).unwrap();
        assert!(files.is_some_and(|files| !files.is_empty()));
        agent
    }

    fn folder_of(data: &Path, agent: &Agent) -> PathBuf {
        data.join("projects").join(BUILT_PROJECTS_DIR).join(&agent.id)
    }

    #[test]
    fn a_report_agent_gets_a_folder_that_reads_back_as_its_document() {
        let (db, data) = (Database::open_in_memory().unwrap(), tempfile::tempdir().unwrap());
        let agent = built(&db, data.path());
        let record = store::load(&db, &agent.id).unwrap().unwrap();
        assert!(record.built);
        assert!(record.main.starts_with("workflows/") && !record.main.contains('\\'), "{}", record.main);
        let root = folder_of(data.path(), &agent);
        assert!(root.join(&record.main).is_file() && root.join("graphrt.yaml").is_file());
        assert!(root.join("README.md").is_file());
        // What graphrt reads from the folder is the agent's document.
        let read = read_back(&root, &record.main).unwrap();
        assert!(same_document(&read.main_yaml, &agent.flow_yaml));
        // The agent itself is untouched: still version 1, the one document.
        assert_eq!(db.get_agent(&agent.id).unwrap().current_version, 1);
        // The main workflow names files; it holds no long SQL any more.
        let main = std::fs::read_to_string(root.join(&record.main)).unwrap();
        assert!(main.contains("metrics/") || main.contains("rules/"), "{main}");
    }

    #[test]
    fn every_saved_draft_that_becomes_a_project_reads_back_the_same() {
        let (db, data) = (Database::open_in_memory().unwrap(), tempfile::tempdir().unwrap());
        let mut projects = 0;
        for name in fixture_names() {
            let yaml = std::fs::read_to_string(fixture_folder().join(&name)).unwrap();
            let agent = make_agent(&db, &yaml);
            let made = attach(&db, data.path(), &agent).unwrap();
            let listed = files(&db, &agent.id).unwrap();
            if made.is_none() {
                assert!(listed.is_empty() && !folder_of(data.path(), &agent).exists(), "{name}");
                continue;
            }
            projects += 1;
            // The Source tab lists exactly the files on disk.
            let root = folder_of(data.path(), &agent);
            for file in &listed {
                let on_disk = std::fs::read_to_string(root.join(&file.path)).unwrap();
                assert_eq!(read_file(&db, &agent.id, &file.path).unwrap(), on_disk, "{name}: {}", file.path);
                assert_eq!(file.bytes, on_disk.len());
            }
        }
        assert!(projects >= 24, "only {projects} drafts became a project");
    }

    #[test]
    fn a_small_agent_stays_one_document_with_no_folder() {
        let (db, data) = (Database::open_in_memory().unwrap(), tempfile::tempdir().unwrap());
        let agent = make_agent(&db, &small_yaml());
        assert_eq!(attach(&db, data.path(), &agent).unwrap(), None);
        assert!(store::load(&db, &agent.id).unwrap().is_none());
        assert!(!data.path().join("projects").exists());
        assert!(files(&db, &agent.id).unwrap().is_empty());
        assert!(read_file(&db, &agent.id, "workflows/x.yaml").is_err());
    }

    #[test]
    fn the_source_tab_lists_the_workflow_first_and_reads_only_listed_files() {
        let (db, data) = (Database::open_in_memory().unwrap(), tempfile::tempdir().unwrap());
        let agent = built(&db, data.path());
        let listed = files(&db, &agent.id).unwrap();
        assert_eq!(listed[0].kind, FileGroup::Workflow);
        assert!(listed.iter().any(|file| file.kind == FileGroup::Sql || file.kind == FileGroup::Rules));
        assert_eq!(listed.last().unwrap().kind, FileGroup::Project);
        for bad in ["../x", "/etc/passwd", "metrics/../../x", "nope.sql", ""] {
            assert!(read_file(&db, &agent.id, bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn a_run_changes_nothing_while_the_folder_and_the_agent_agree() {
        let (db, data) = (Database::open_in_memory().unwrap(), tempfile::tempdir().unwrap());
        let agent = built(&db, data.path());
        let (same, run) = crate::projects::prepare_run(&db, db.get_agent(&agent.id).unwrap()).unwrap();
        assert_eq!((same.current_version, run.is_none()), (1, true), "a built agent keeps the agent's own workspace");
        assert!(crate::projects::run_for_version(&db, &agent.id, 1).unwrap().is_none());
        assert!(crate::projects::agent_project(&db, &agent.id).unwrap().is_none());
    }

    #[test]
    fn a_file_edited_in_the_folder_becomes_a_new_version() {
        let (db, data) = (Database::open_in_memory().unwrap(), tempfile::tempdir().unwrap());
        let agent = built(&db, data.path());
        let sql = files(&db, &agent.id).unwrap().into_iter().find(|file| file.kind == FileGroup::Sql).unwrap();
        let path = folder_of(data.path(), &agent).join(&sql.path);
        let edited = format!("{}\n-- edited by hand\n", std::fs::read_to_string(&path).unwrap());
        std::fs::write(&path, &edited).unwrap();
        let (updated, _) = crate::projects::prepare_run(&db, db.get_agent(&agent.id).unwrap()).unwrap();
        assert_eq!(updated.current_version, 2);
        assert!(updated.flow_yaml.contains("edited by hand"));
        assert_eq!(read_file(&db, &agent.id, &sql.path).unwrap().trim_end(), edited.trim_end());
        // Read again: nothing more to do.
        let (again, _) = crate::projects::prepare_run(&db, db.get_agent(&agent.id).unwrap()).unwrap();
        assert_eq!(again.current_version, 2);
    }

    #[test]
    fn a_version_saved_in_the_app_is_written_to_the_folder() {
        let (db, data) = (Database::open_in_memory().unwrap(), tempfile::tempdir().unwrap());
        let agent = built(&db, data.path());
        let sql = files(&db, &agent.id).unwrap().into_iter().find(|file| file.kind == FileGroup::Sql).unwrap();
        let old = read_file(&db, &agent.id, &sql.path).unwrap();
        // A chat change or the Nodes view saves a new version of the document.
        let changed =
            agent.flow_yaml.replacen(old.lines().next().unwrap().trim(), "SELECT 'changed in the app' AS x --", 1);
        assert_ne!(changed, agent.flow_yaml);
        let saved = db.update_agent_flow(&agent.id, &changed, "Changed in the app").unwrap();
        assert_eq!(saved.current_version, 2);
        let (run, _) = crate::projects::prepare_run(&db, saved).unwrap();
        // No extra version, and the folder says what the agent says.
        assert_eq!(run.current_version, 2);
        let record = store::load(&db, &agent.id).unwrap().unwrap();
        let root = folder_of(data.path(), &agent);
        let read = read_back(&root, &record.main).unwrap();
        assert!(same_document(&read.main_yaml, &run.flow_yaml));
        let on_disk = std::fs::read_to_string(root.join(&sql.path)).unwrap();
        assert!(on_disk.contains("changed in the app"), "{on_disk}");
    }

    #[test]
    fn a_missing_folder_does_not_stop_a_run() {
        let (db, data) = (Database::open_in_memory().unwrap(), tempfile::tempdir().unwrap());
        let agent = built(&db, data.path());
        std::fs::remove_dir_all(folder_of(data.path(), &agent)).unwrap();
        let (same, run) = crate::projects::prepare_run(&db, db.get_agent(&agent.id).unwrap()).unwrap();
        assert_eq!((same.current_version, run.is_none()), (1, true));
        // The Source tab still shows the files: they come from the agent, not from the disk.
        assert!(!files(&db, &agent.id).unwrap().is_empty());
    }

    #[test]
    fn the_folder_goes_with_a_deleted_agent_and_only_that_folder() {
        let (db, data) = (Database::open_in_memory().unwrap(), tempfile::tempdir().unwrap());
        let (first, second) = (built(&db, data.path()), built(&db, data.path()));
        forget(data.path(), &first.id).unwrap();
        assert!(!folder_of(data.path(), &first).exists());
        assert!(folder_of(data.path(), &second).is_dir());
        // A folder that is not there, and ids that are paths, do nothing and do not fail.
        forget(data.path(), &first.id).unwrap();
        std::fs::write(data.path().join("keep.txt"), "x").unwrap();
        for hostile in ["..", "../..", "a/b", "", "/", "..\\x"] {
            forget(data.path(), hostile).unwrap();
        }
        assert!(data.path().join("keep.txt").is_file() && folder_of(data.path(), &second).is_dir());
    }

    #[test]
    fn a_folder_that_cannot_be_made_leaves_one_document() {
        let (db, data) = (Database::open_in_memory().unwrap(), tempfile::tempdir().unwrap());
        // `projects` is a file, so the folder cannot be made.
        std::fs::write(data.path().join("projects"), "in the way").unwrap();
        let agent = make_agent(&db, &report_yaml());
        assert!(attach(&db, data.path(), &agent).is_err());
        assert!(store::load(&db, &agent.id).unwrap().is_none());
        assert!(files(&db, &agent.id).unwrap().is_empty());
    }

    /// The catalog with the report plugins published while a save is checked, as in the app.
    struct PublishedCatalog(#[allow(dead_code)] tokio::sync::MutexGuard<'static, ()>);

    fn published_catalog() -> PublishedCatalog {
        let lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.blocking_lock();
        crate::plugins::active::publish_catalog(Some(std::sync::Arc::new(crate::plugins::tests::report_catalog())));
        PublishedCatalog(lock)
    }

    impl Drop for PublishedCatalog {
        fn drop(&mut self) {
            crate::plugins::active::publish_catalog(None);
        }
    }

    fn edited_file(db: &Database, agent: &Agent, group: FileGroup) -> (ProjectFile, String) {
        let file = files(db, &agent.id).unwrap().into_iter().find(|file| file.kind == group).unwrap();
        let text = read_file(db, &agent.id, &file.path).unwrap();
        (file, text)
    }

    #[test]
    fn a_file_saved_from_the_source_tab_is_a_new_version_and_the_folder_follows() {
        let _catalog = published_catalog();
        let (db, data) = (Database::open_in_memory().unwrap(), tempfile::tempdir().unwrap());
        let agent = built(&db, data.path());
        let (file, text) = edited_file(&db, &agent, FileGroup::Sql);
        assert!(file.editable && !file.hash.is_empty());
        let new = format!("{text}\n-- saved from the Source tab");
        let saved = save_file(&db, &agent.id, &file.path, &new, &file.hash, 1).unwrap();
        assert_eq!((saved.agent.current_version, saved.note), (2, None));
        let versions = db.list_agent_versions(&agent.id).unwrap();
        assert!(versions
            .iter()
            .any(|version| version.change_summary == format!("Edited {} in the Source tab", file.path)));
        assert_eq!(read_file(&db, &agent.id, &file.path).unwrap(), new);
        let on_disk = std::fs::read_to_string(folder_of(data.path(), &agent).join(&file.path)).unwrap();
        assert_eq!(on_disk, new);
        // The hash moved on with the text, and a run adds no version.
        let now = files(&db, &agent.id).unwrap().into_iter().find(|candidate| candidate.path == file.path).unwrap();
        assert_ne!(now.hash, file.hash);
        let (run, _) = crate::projects::prepare_run(&db, db.get_agent(&agent.id).unwrap()).unwrap();
        assert_eq!(run.current_version, 2);
        // The same edit again, from the old text, is refused: nobody overwrites what they did not see.
        assert!(save_file(&db, &agent.id, &file.path, &new, &file.hash, 2).is_err());
    }

    #[test]
    fn an_instruction_file_can_be_saved_too() {
        let _catalog = published_catalog();
        let (db, data) = (Database::open_in_memory().unwrap(), tempfile::tempdir().unwrap());
        let agent = built(&db, data.path());
        let (file, text) = edited_file(&db, &agent, FileGroup::Rules);
        let saved = save_file(&db, &agent.id, &file.path, &format!("{text} No semicolons."), &file.hash, 1).unwrap();
        assert!(saved.agent.flow_yaml.contains("No semicolons."));
    }

    #[test]
    fn a_save_that_could_overwrite_something_unseen_or_break_the_agent_is_refused() {
        let _catalog = published_catalog();
        let (db, data) = (Database::open_in_memory().unwrap(), tempfile::tempdir().unwrap());
        let agent = built(&db, data.path());
        let (sql, text) = edited_file(&db, &agent, FileGroup::Sql);
        let (rule, rule_text) = edited_file(&db, &agent, FileGroup::Rules);
        let ok = |text: &str| save_file(&db, &agent.id, &sql.path, text, &sql.hash, 1);
        assert!(ok("").is_err() && ok("   \n").is_err(), "an empty file");
        assert!(ok(&"x".repeat(config_split::LIMITS.sql_bytes + 1)).is_err(), "too large");
        assert!(save_file(&db, &agent.id, &rule.path, &format!("{rule_text}<!-- note -->"), &rule.hash, 1).is_err());
        assert!(matches!(save_file(&db, &agent.id, &sql.path, &text, "0000", 1), Err(AppError::InvalidInput(_))));
        assert!(matches!(
            save_file(&db, &agent.id, &sql.path, &text, &sql.hash, 7),
            Err(AppError::VersionConflict { .. })
        ));
        // Only SQL and instructions, only files the agent has.
        let main = files(&db, &agent.id).unwrap().into_iter().find(|file| file.kind == FileGroup::Workflow).unwrap();
        assert!(!main.editable);
        for path in [
            main.path.as_str(),
            "graphrt.yaml",
            "README.md",
            "../x.sql",
            "metrics/../../x.sql",
            "metrics/none.sql",
            "/etc/passwd",
        ] {
            assert!(save_file(&db, &agent.id, path, "SELECT 1", "x", 1).is_err(), "{path}");
        }
        // The builder is changing this agent: wait.
        let guard = crate::agent_builder::edit_lock::begin_builder_edit(&agent.id);
        assert!(matches!(ok(&format!("{text}\n-- x")), Err(AppError::BuilderBusy)));
        drop(guard);
        assert_eq!(db.get_agent(&agent.id).unwrap().current_version, 1, "nothing was saved");
        // An agent that is one document has no files to save.
        let small = make_agent(&db, &small_yaml());
        assert!(save_file(&db, &small.id, "metrics/a.sql", "SELECT 1", "x", 1).is_err());
    }

    #[test]
    fn a_folder_changed_on_disk_meanwhile_is_not_overwritten_by_a_save() {
        let _catalog = published_catalog();
        let (db, data) = (Database::open_in_memory().unwrap(), tempfile::tempdir().unwrap());
        let agent = built(&db, data.path());
        let (file, text) = edited_file(&db, &agent, FileGroup::Sql);
        let (other, other_text) = edited_file(&db, &agent, FileGroup::Rules);
        let mine = format!("{other_text} by hand");
        std::fs::write(folder_of(data.path(), &agent).join(&other.path), &mine).unwrap();
        let saved = save_file(&db, &agent.id, &file.path, &format!("{text}\n-- x"), &file.hash, 1).unwrap();
        assert!(saved.note.is_some_and(|note| note.contains("changed on disk")));
        assert_eq!(std::fs::read_to_string(folder_of(data.path(), &agent).join(&other.path)).unwrap(), mine);
    }

    #[test]
    fn the_project_is_exported_as_a_zip_that_import_reads_again() {
        let (db, data) = (Database::open_in_memory().unwrap(), tempfile::tempdir().unwrap());
        let agent = built(&db, data.path());
        let out = tempfile::tempdir().unwrap();
        let written = export_zip(&db, &agent.id, &out.path().join("my report")).unwrap();
        assert_eq!(written, out.path().join("my report.zip"));
        assert!(!out.path().join("my report.zip.part").exists());
        let unpacked = out.path().join("unpacked");
        crate::projects::archive::unpack_file(&written, &unpacked).unwrap();
        let root = crate::projects::archive::content_root(&unpacked);
        let record = store::load(&db, &agent.id).unwrap().unwrap();
        let read = read_back(&root, &record.main).unwrap();
        assert!(same_document(&read.main_yaml, &agent.flow_yaml), "the zip does not read back as the agent");
        let readme = std::fs::read_to_string(root.join("README.md")).unwrap();
        assert!(readme.contains("may name your clients") && readme.contains("No example data"));
        // Every file is the project's own: nothing else travels.
        let mut names: Vec<String> = walk_files(&root);
        names.sort();
        let mut expected: Vec<String> = files(&db, &agent.id).unwrap().into_iter().map(|file| file.path).collect();
        expected.sort();
        assert_eq!(names, expected);
    }

    fn walk_files(root: &Path) -> Vec<String> {
        let mut found = Vec::new();
        let mut pending = vec![root.to_path_buf()];
        while let Some(folder) = pending.pop() {
            for entry in std::fs::read_dir(&folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    pending.push(path);
                } else {
                    found.push(
                        path.strip_prefix(root)
                            .unwrap()
                            .components()
                            .map(|part| part.as_os_str().to_string_lossy().into_owned())
                            .collect::<Vec<_>>()
                            .join("/"),
                    );
                }
            }
        }
        found
    }

    #[test]
    fn an_export_that_cannot_be_made_says_why_and_leaves_nothing() {
        let (db, data) = (Database::open_in_memory().unwrap(), tempfile::tempdir().unwrap());
        let agent = built(&db, data.path());
        let out = tempfile::tempdir().unwrap();
        assert!(export_zip(&db, &agent.id, out.path()).is_err(), "a folder is not a file name");
        assert!(export_zip(&db, &agent.id, &out.path().join("missing").join("a.zip")).is_err());
        assert!(walk_files(out.path()).is_empty());
        let small = make_agent(&db, &small_yaml());
        assert!(export_zip(&db, &small.id, &out.path().join("a.zip")).is_err());
    }

    #[test]
    fn an_agent_that_is_one_document_can_be_split_and_put_back() {
        let (db, data) = (Database::open_in_memory().unwrap(), tempfile::tempdir().unwrap());
        let agent = make_agent(&db, &report_yaml());
        let Conversion::Split(made) = convert(&db, data.path(), &agent).unwrap() else { panic!("nothing was split") };
        assert!(!made.is_empty());
        assert_eq!(convert(&db, data.path(), &agent).unwrap(), Conversion::AlreadyAProject);
        assert!(!files(&db, &agent.id).unwrap().is_empty());
        let after = db.get_agent(&agent.id).unwrap();
        assert_eq!(
            (after.current_version, after.flow_yaml.as_str()),
            (1, agent.flow_yaml.as_str()),
            "the document did not change"
        );
        assert!(detach(&db, data.path(), &agent.id).unwrap());
        assert!(files(&db, &agent.id).unwrap().is_empty());
        assert!(!folder_of(data.path(), &agent).exists());
        assert!(!detach(&db, data.path(), &agent.id).unwrap());
        let again = db.get_agent(&agent.id).unwrap();
        assert_eq!((again.current_version, again.flow_yaml.as_str()), (1, agent.flow_yaml.as_str()));
        // Something small has nothing to split, and an imported project is not the builder's to take apart.
        let small = make_agent(&db, &small_yaml());
        assert_eq!(convert(&db, data.path(), &small).unwrap(), Conversion::NothingToSplit);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod markets_tests {
    use super::*;
    use crate::agent_builder::markets;
    use crate::storage::models::{AgentKind, NewAgent};

    const READS_RATES: &str = r#"version: "1"
name: converted
graph:
  nodes:
    - { id: start, type: start }
    - id: numbers
      type: duckdb.query
      tables: { markets: { path: config/markets.csv } }
      sql: "SELECT t.country, sum(t.gmv * m.rate_to_usd) AS gmv_usd FROM tx t JOIN markets m ON m.country = t.country GROUP BY 1"
    - { id: end, type: end }
  edges:
    - { source: start, target: numbers }
    - { source: numbers, target: end }
"#;

    fn agent(db: &Database) -> Agent {
        db.create_agent(NewAgent {
            name: "Converted".into(),
            kind: AgentKind::Task,
            description: String::new(),
            flow_yaml: READS_RATES.into(),
        })
        .unwrap()
    }

    #[test]
    fn a_report_that_reads_the_rates_file_gets_a_folder_with_it_and_a_hand_edit_stays() {
        let db = Database::open_in_memory().unwrap();
        let data = tempfile::tempdir().unwrap();
        let agent = agent(&db);
        let first = markets::skeleton(&["Indonesia".to_owned(), "Vietnam".to_owned()]);
        save_markets(&db, &agent.id, &first).unwrap();
        assert!(attach(&db, data.path(), &agent).unwrap().is_some(), "the file makes it a project though it is small");
        let file = built_record(&db, &agent.id).unwrap().unwrap().folder.join(markets::PATH);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), first);

        // The person edits it; a later save of the agent does not write over it.
        std::fs::write(&file, "country,currency,rate_to_usd\nIndonesia,IDR,0.00006\n").unwrap();
        assert!(matches!(sync_after_save(&db, &agent), Sync::Written | Sync::Conflict));
        assert!(std::fs::read_to_string(&file).unwrap().contains("0.00006"));
    }

    #[test]
    fn rates_given_in_a_message_replace_the_file_and_are_not_taken_for_a_hand_edit() {
        let db = Database::open_in_memory().unwrap();
        let data = tempfile::tempdir().unwrap();
        let agent = agent(&db);
        save_markets(&db, &agent.id, &markets::skeleton(&["Indonesia".to_owned()])).unwrap();
        attach(&db, data.path(), &agent).unwrap().unwrap();
        let given = "country,currency,rate_to_usd\nIndonesia,IDR,0.000061\n";
        save_markets(&db, &agent.id, given).unwrap();
        let file = built_record(&db, &agent.id).unwrap().unwrap().folder.join(markets::PATH);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), given);
        assert_eq!(sync_after_save(&db, &agent), Sync::Written, "the folder was in step with the agent");
    }

    #[test]
    fn an_agent_with_no_folder_only_keeps_the_text() {
        let db = Database::open_in_memory().unwrap();
        let agent = agent(&db);
        save_markets(&db, &agent.id, "country,currency,rate_to_usd\nIndonesia,IDR,0.1\n").unwrap();
        assert!(db.get_agent_setting(&agent.id, MARKETS_KEY).unwrap().is_some());
    }
}
