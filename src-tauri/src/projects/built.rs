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
         `graphrt run {main}`.\n"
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
    if rendered.layout == Layout::Single {
        return Ok(None);
    }
    let root = data_dir.join("projects").join(BUILT_PROJECTS_DIR).join(&agent.id);
    let made = (|| -> AppResult<Option<Vec<String>>> {
        std::fs::create_dir_all(&root).map_err(invalid)?;
        let root = std::fs::canonicalize(&root).map_err(invalid)?;
        write(&root, &rendered, &[])?;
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

fn locked() -> std::sync::MutexGuard<'static, ()> {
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
    let read = read_back(&record.folder, &record.main)?;
    record.copies.insert(agent.current_version, read.fingerprint.clone());
    record.fingerprint = read.fingerprint;
    record.read_at = crate::storage::now_rfc3339();
    store::save(db, &agent.id, record)?;
    save_map(db, &agent.id, &rendered.path_map)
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

/// The agent as it is now for a change to start from: a built agent's folder edited by hand
/// since the last look is read first (a new version), so the change starts from what the folder
/// says. Other agents, and any failure, give the agent as stored.
pub fn fresh(db: &Database, agent: Agent) -> Agent {
    match built_record(db, &agent.id) {
        Ok(Some(record)) => prepare(db, agent, record),
        _ => agent,
    }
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
            Some(old) if old != text => changed.push(ChangedFile { path: path.clone(), change: FileChange::Changed }),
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
        .map(|(path, text)| ProjectFile { path: path.clone(), kind: group_of(path), bytes: text.len() })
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
}
