//! The builder writing a chat change into the folder of an imported project.
//!
//! Without the person's say-so a chat change to an imported agent stays in the app: the folder
//! is theirs. With one tick on the agent's page ("Let the builder change the files in this
//! folder") the change is written where it came from:
//!
//! - a text that the project's workflow reads from a file (`file:` of a prompt message or a
//!   `duckdb.query`, the SQL and instruction files) is written to that same file, so the
//!   workflow keeps its `file:` and the files keep their names;
//! - what the project holds in the workflow itself stays there; the workflow file is rewritten
//!   only when something outside those files changed (comments in a rewritten workflow file are
//!   not kept, which the page says);
//! - nothing else is created or removed: a step added in the chat holds its text inline, a file
//!   no step reads any more stays.
//!
//! The model never sees any of this: it gets and writes one document ([`super::built`] does the same
//! for projects the builder made). [`plan`] works out what would be written without writing; the
//! files it touches go into the version's summary and the reply. [`apply`] writes after the version
//! is saved, and not when the folder changed since the plan (the person's edit is kept).

use std::collections::BTreeMap;

use serde_json::Value as Json;

use super::built::{locked, ChangedFile, FileChange, Sync};
use super::store::{self, LinkedCopy};
use super::{config, config_path, workflows};
use crate::agent_builder::config_split::{self, folder, paths, FileKind, LIMITS};
use crate::error::{AppError, AppResult};
use crate::storage::models::Agent;
use crate::storage::Database;

/// Agent setting key of the person's tick.
const SETTING_KEY: &str = "builder_writes";

/// Whether the person let the builder change the files of this agent's project folder.
pub fn allowed(db: &Database, agent_id: &str) -> bool {
    matches!(db.get_agent_setting(agent_id, SETTING_KEY), Ok(Some(Json::Bool(true))))
}

/// Saves the tick.
///
/// # Errors
/// `InvalidInput` for an agent that was not imported from a folder (the builder's own projects
/// are its own to change); storage errors.
pub fn set_allowed(db: &Database, agent_id: &str, allowed: bool) -> AppResult<()> {
    match store::load(db, agent_id)? {
        Some(record) if !record.built => db.set_agent_setting(agent_id, SETTING_KEY, &Json::Bool(allowed)),
        _ => Err(AppError::InvalidInput("this agent was not imported from a folder".into())),
    }
}

/// What a change would write to the folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    /// The fingerprint of the folder the plan was made from.
    expected: String,
    /// The workflow file's new text, when it changes.
    main: Option<String>,
    /// Project path to new text, for the files the workflow reads.
    files: BTreeMap<String, String>,
    /// What the plan touches, for the summary and the reply.
    pub changed: Vec<ChangedFile>,
}

fn invalid(error: impl std::fmt::Display) -> AppError {
    AppError::InvalidInput(error.to_string())
}

/// A project's relative folder as the project paths spell it (`""` for the project folder).
fn relative(root: &std::path::Path, folder: &std::path::Path) -> String {
    match workflows::display_relative(root, folder).as_str() {
        "." => String::new(),
        other => other.to_owned(),
    }
}

/// What writing `new_flow_yaml` (the joined document of the new version) into the folder of the
/// imported agent `agent_id` would do. `None` when the person did not allow it, or for an agent
/// that was not imported or whose folder is gone.
///
/// # Errors
/// `InvalidInput` when the folder's workflow cannot be read or a file is over the limits.
pub fn plan(db: &Database, agent_id: &str, new_flow_yaml: &str) -> AppResult<Option<Plan>> {
    let Some(record) = store::load(db, agent_id)?.filter(|record| !record.built) else { return Ok(None) };
    if !allowed(db, agent_id) || !record.folder.is_dir() {
        return Ok(None);
    }
    let root = std::fs::canonicalize(&record.folder).map_err(invalid)?;
    let main_path = root.join(&record.main);
    let original: Json =
        serde_saphyr::from_str(&std::fs::read_to_string(&main_path).map_err(invalid)?).map_err(invalid)?;
    let new: Json = serde_saphyr::from_str(new_flow_yaml).map_err(invalid)?;
    let references: BTreeMap<String, config_split::DocumentSlot> = config_split::reference_slots(&original)
        .map_err(invalid)?
        .into_iter()
        .map(|slot| (slot.key.clone(), slot))
        .collect();
    let main_folder = main_path.parent().map(std::path::Path::to_path_buf).unwrap_or_else(|| root.clone());
    let workflow_dir = relative(&root, &main_folder);
    let project_dir = relative(&root, &workflows::project_dir_of(&root, &main_folder));

    let mut out = new.clone();
    let mut files = BTreeMap::new();
    for slot in config_split::text_slots(&new).map_err(invalid)? {
        let Some(reference) = references.get(&slot.key).filter(|reference| reference.kind == slot.kind) else {
            continue;
        };
        let base = if slot.kind == FileKind::Rule { &workflow_dir } else { &project_dir };
        let path = paths::resolve(base, &reference.value).map_err(invalid)?;
        let max = if slot.kind == FileKind::Rule { LIMITS.rule_bytes } else { LIMITS.sql_bytes };
        if slot.value.len() > max {
            return Err(AppError::InvalidInput(format!("the text for {path} is larger than a project file may be")));
        }
        // The workflow names the file again, as it did (and keeps its `required` and `strip_comments`).
        if let Some(Json::Object(owner)) = out.pointer_mut(&slot.owner) {
            owner.remove(if slot.kind == FileKind::Rule { "text" } else { "sql" });
            owner.insert("file".to_owned(), Json::String(reference.value.clone()));
            if let Some(Json::Object(was)) = original.pointer(&reference.owner) {
                for key in ["required", "strip_comments"] {
                    if let Some(value) = was.get(key) {
                        owner.insert(key.to_owned(), value.clone());
                    }
                }
            }
        }
        files.insert(path, (slot.kind, slot.value));
    }
    // Only the files whose text changes are written (a prompt file is compared as graphrt reads
    // it, without its comments).
    let on_disk = folder::read_files(&root, &files.keys().cloned().collect::<Vec<_>>()).map_err(invalid)?;
    let mut changed = Vec::new();
    let mut to_write = BTreeMap::new();
    for (path, (kind, text)) in files {
        let same = on_disk.get(&path).is_some_and(|current| match kind {
            FileKind::Rule => graphrt_core::prompt_files::strip_comments(current) == text,
            FileKind::Sql => *current == text,
        });
        if !same {
            let change = if on_disk.contains_key(&path) { FileChange::Changed } else { FileChange::Added };
            changed.push(ChangedFile { path: path.clone(), change });
            to_write.insert(path, text);
        }
    }
    let main = (out != original).then(|| serde_saphyr::to_string(&out)).transpose().map_err(invalid)?;
    if main.is_some() {
        changed.push(ChangedFile { path: record.main.clone(), change: FileChange::Changed });
    }
    changed.sort_by(|left, right| left.path.cmp(&right.path));
    Ok(Some(Plan { expected: record.fingerprint, main, files: to_write, changed }))
}

/// Writes `plan` after the new version `agent` was saved, and records that the folder holds it (so
/// the next run adds no version). Not written when the folder changed since the plan was made
/// ([`Sync::Conflict`]); never fails the save.
pub fn apply(db: &Database, agent: &Agent, plan: &Plan) -> Sync {
    let _guard = locked();
    let result = (|| -> AppResult<Sync> {
        let Some(mut record) = store::load(db, &agent.id)?.filter(|record| !record.built) else {
            return Ok(Sync::Skipped);
        };
        let project = config::find(&record.folder)?;
        let read_now = |record: &store::ProjectRecord| {
            workflows::read_project(
                &record.folder,
                &record.main,
                config_path(&record.folder, project.as_ref()).as_deref(),
                project.as_ref().and_then(|config| config.model.as_ref()),
            )
        };
        if read_now(&record)?.fingerprint != plan.expected {
            return Ok(Sync::Conflict);
        }
        let mut all: BTreeMap<String, String> = plan.files.clone();
        if let Some(main) = &plan.main {
            all.insert(record.main.clone(), main.clone());
        }
        let root = std::fs::canonicalize(&record.folder).map_err(invalid)?;
        folder::write_files(&root, &all, &[]).map_err(invalid)?;
        let read = read_now(&record)?;
        record.copies.insert(agent.current_version, read.fingerprint.clone());
        record.fingerprint = read.fingerprint.clone();
        record.read_at = crate::storage::now_rfc3339();
        store::save_copy(db, &agent.id, &read.fingerprint, &LinkedCopy { linked: read.linked })?;
        store::save(db, &agent.id, &record)?;
        Ok(Sync::Written)
    })();
    result.unwrap_or_else(|error| {
        log::warn!("agent {}: the project folder could not be written: {error}", agent.id);
        Sync::Skipped
    })
}

/// Writes the files of a version that was saved without a plan (Restore, so Undo and Redo): the
/// same plan and write, from the saved version.
pub fn sync_saved(db: &Database, agent: &Agent) -> Sync {
    match plan(db, &agent.id, &agent.flow_yaml) {
        Ok(Some(plan)) => apply(db, agent, &plan),
        Ok(None) => Sync::NotBuilt,
        Err(error) => {
            log::warn!("agent {}: the project folder could not be planned: {error}", agent.id);
            Sync::Skipped
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
pub(crate) mod tests {
    use std::path::{Path, PathBuf};

    use super::*;
    use crate::projects::store::{Budgets, ProjectRecord};
    use crate::storage::models::{AgentKind, NewAgent};

    pub(crate) const MAIN: &str = "workflows/shop.yaml";
    pub(crate) const SQL: &str = "metrics/totals.sql";
    pub(crate) const RULES: &str = "rules/style.md";

    const WORKFLOW: &str = "# the shop's own comment, which a rewrite would lose\nversion: \"1\"\nname: shop\n\
        graph:\n  nodes:\n    - id: start\n      type: start\n      variables:\n        - { variable: month, type: text-input, required: true, label: Month }\n\
        \x20   - id: numbers\n      type: duckdb.query\n      tables:\n        sales: data/sales.csv\n      params: { month: \"{{#start.month#}}\" }\n      file: metrics/totals.sql\n\
        \x20   - id: pii\n      type: text-check\n      text: [numbers, data]\n      forbid: [{ detect: email }, { detect: phone }]\n      on_fail: error\n\
        \x20   - id: check\n      type: rule-check\n      values:\n        facts: [numbers, data, value]\n      rules:\n        - { id: empty, when: \"facts.total == 0\", severity: error, message: \"No sales\" }\n      on_fail: output\n\
        \x20   - id: write\n      type: llm\n      model: { provider: anthropic, name: claude-haiku-4-5 }\n      prompt_template:\n\
        \x20       - { role: system, file: ../rules/style.md }\n        - { role: user, text: \"Totals: {{#numbers.data.value#}}\" }\n\
        \x20   - id: end\n      type: end\n      outputs:\n        - { variable: note, value_selector: [write, text], value_type: string }\n\
        \x20 edges:\n    - { source: start, target: numbers }\n    - { source: numbers, target: pii }\n    - { source: pii, target: check }\n    - { source: check, target: write }\n    - { source: write, target: end }\n";

    pub(crate) const STYLE: &str = "<!-- the editor's note -->Write short sentences.\nEvery number has its source.\n";
    pub(crate) const TOTALS: &str = "SELECT {'total': sum(amount)} AS facts\nFROM sales\nWHERE month = $month\n";

    /// An imported project in a temporary folder, as the agent it became.
    pub(crate) fn imported(db: &Database) -> (tempfile::TempDir, PathBuf, Agent) {
        let parent = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(parent.path()).unwrap().join("shop");
        for (path, text) in [
            ("graphrt.yaml", "run:\n  timeout_ms: 1000\n"),
            (MAIN, WORKFLOW),
            (SQL, TOTALS),
            (RULES, STYLE),
            ("data/sales.csv", "month,amount\n2026-10,5\n"),
        ] {
            let target = root.join(path);
            std::fs::create_dir_all(target.parent().unwrap()).unwrap();
            std::fs::write(target, text).unwrap();
        }
        let read = workflows::read_project(&root, MAIN, Some(&root.join("graphrt.yaml")), None).unwrap();
        let agent = db
            .create_agent(NewAgent {
                name: "Shop".into(),
                kind: AgentKind::Task,
                description: String::new(),
                flow_yaml: read.main_yaml.clone(),
            })
            .unwrap();
        let record = ProjectRecord {
            folder: root.clone(),
            main: MAIN.to_owned(),
            fingerprint: read.fingerprint.clone(),
            read_at: crate::storage::now_rfc3339(),
            budgets: Budgets::default(),
            copies: [(agent.current_version, read.fingerprint.clone())].into(),
            built: false,
        };
        store::save_copy(db, &agent.id, &read.fingerprint, &LinkedCopy { linked: read.linked }).unwrap();
        store::save(db, &agent.id, &record).unwrap();
        (parent, root, agent)
    }

    fn text(root: &Path, path: &str) -> String {
        std::fs::read_to_string(root.join(path)).unwrap()
    }

    fn edited(flow_yaml: &str, old: &str, new: &str) -> String {
        let mut document: Json = serde_saphyr::from_str(flow_yaml).unwrap();
        fn walk(value: &mut Json, old: &str, new: &str) {
            match value {
                Json::String(text) if text == old => *text = new.to_owned(),
                Json::Array(items) => items.iter_mut().for_each(|item| walk(item, old, new)),
                Json::Object(fields) => fields.values_mut().for_each(|item| walk(item, old, new)),
                _ => {}
            }
        }
        walk(&mut document, old, new);
        serde_saphyr::to_string(&document).unwrap()
    }

    fn saved(db: &Database, agent: &Agent, flow_yaml: &str) -> Agent {
        db.update_agent_flow(&agent.id, flow_yaml, "A chat change").unwrap()
    }

    #[test]
    fn nothing_is_planned_until_the_person_lets_the_builder() {
        let db = Database::open_in_memory().unwrap();
        let (_keep, root, agent) = imported(&db);
        let new = edited(&agent.flow_yaml, TOTALS, "SELECT 1 AS total\n");
        assert_eq!(plan(&db, &agent.id, &new).unwrap(), None);
        assert!(crate::projects::changes_stay_in_the_app(&db, &agent.id));
        set_allowed(&db, &agent.id, true).unwrap();
        assert!(allowed(&db, &agent.id) && !crate::projects::changes_stay_in_the_app(&db, &agent.id));
        assert!(plan(&db, &agent.id, &new).unwrap().is_some());
        set_allowed(&db, &agent.id, false).unwrap();
        assert_eq!(plan(&db, &agent.id, &new).unwrap(), None);
        assert_eq!(text(&root, SQL), TOTALS);
    }

    #[test]
    fn the_tick_is_for_imported_agents_only() {
        let db = Database::open_in_memory().unwrap();
        let other = db
            .create_agent(NewAgent {
                name: "Plain".into(),
                kind: AgentKind::Task,
                description: String::new(),
                flow_yaml: "name: p\ngraph:\n  nodes: []\n  edges: []\n".into(),
            })
            .unwrap();
        assert!(set_allowed(&db, &other.id, true).is_err());
        assert!(!allowed(&db, &other.id));
        assert!(!crate::projects::changes_stay_in_the_app(&db, &other.id));
    }

    #[test]
    fn a_changed_query_and_instruction_are_written_to_their_own_files_and_the_workflow_file_is_left_alone() {
        let db = Database::open_in_memory().unwrap();
        let (_keep, root, agent) = imported(&db);
        set_allowed(&db, &agent.id, true).unwrap();
        let new = edited(
            &edited(&agent.flow_yaml, TOTALS, "SELECT 2 AS total\n"),
            "Write short sentences.\nEvery number has its source.\n",
            "Write long sentences.\n",
        );
        let plan = plan(&db, &agent.id, &new).unwrap().unwrap();
        assert_eq!(
            plan.changed,
            [
                ChangedFile { path: SQL.into(), change: FileChange::Changed },
                ChangedFile { path: RULES.into(), change: FileChange::Changed }
            ]
        );
        assert_eq!(plan.main, None);
        let updated = saved(&db, &agent, &new);
        assert_eq!(apply(&db, &updated, &plan), Sync::Written);
        assert_eq!(text(&root, SQL), "SELECT 2 AS total\n");
        assert_eq!(text(&root, RULES), "Write long sentences.\n");
        // The workflow file is the person's, byte for byte, comment included.
        assert_eq!(text(&root, MAIN), WORKFLOW);
        // The folder reads back as the new version, and a run finds nothing more to do.
        let (run, _) = crate::projects::prepare_run(&db, db.get_agent(&agent.id).unwrap()).unwrap();
        assert_eq!(run.current_version, updated.current_version);
    }

    #[test]
    fn a_file_whose_text_did_not_change_is_not_rewritten_and_keeps_its_comments() {
        let db = Database::open_in_memory().unwrap();
        let (_keep, root, agent) = imported(&db);
        set_allowed(&db, &agent.id, true).unwrap();
        let new = edited(&agent.flow_yaml, TOTALS, "SELECT 3 AS total\n");
        let plan = plan(&db, &agent.id, &new).unwrap().unwrap();
        assert_eq!(plan.changed.iter().map(|file| file.path.as_str()).collect::<Vec<_>>(), [SQL]);
        let updated = saved(&db, &agent, &new);
        assert_eq!(apply(&db, &updated, &plan), Sync::Written);
        assert_eq!(text(&root, RULES), STYLE, "the instruction file, comment included, is as it was");
    }

    #[test]
    fn a_step_the_chat_added_is_written_into_the_workflow_file_with_the_files_still_named() {
        let db = Database::open_in_memory().unwrap();
        let (_keep, root, agent) = imported(&db);
        set_allowed(&db, &agent.id, true).unwrap();
        let mut document: Json = serde_saphyr::from_str(&agent.flow_yaml).unwrap();
        document["graph"]["nodes"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({"id": "extra", "type": "template-transform", "template": "x"}));
        let new = serde_saphyr::to_string(&document).unwrap();
        let plan = plan(&db, &agent.id, &new).unwrap().unwrap();
        assert_eq!(plan.changed, [ChangedFile { path: MAIN.into(), change: FileChange::Changed }]);
        let updated = saved(&db, &agent, &new);
        assert_eq!(apply(&db, &updated, &plan), Sync::Written);
        let main = text(&root, MAIN);
        assert!(
            main.contains("extra") && main.contains("metrics/totals.sql") && main.contains("../rules/style.md"),
            "{main}"
        );
        assert!(!main.contains("SELECT sum(amount)"), "the query went back into the workflow: {main}");
        assert_eq!(text(&root, SQL), TOTALS);
        let (run, _) = crate::projects::prepare_run(&db, db.get_agent(&agent.id).unwrap()).unwrap();
        assert_eq!(run.current_version, updated.current_version);
    }

    #[test]
    fn a_file_edited_after_the_plan_is_not_overwritten() {
        let db = Database::open_in_memory().unwrap();
        let (_keep, root, agent) = imported(&db);
        set_allowed(&db, &agent.id, true).unwrap();
        let new = edited(&agent.flow_yaml, TOTALS, "SELECT 4 AS total\n");
        let plan = plan(&db, &agent.id, &new).unwrap().unwrap();
        let updated = saved(&db, &agent, &new);
        std::fs::write(root.join(SQL), "SELECT 'mine' AS total\n").unwrap();
        assert_eq!(apply(&db, &updated, &plan), Sync::Conflict);
        assert_eq!(text(&root, SQL), "SELECT 'mine' AS total\n");
    }

    #[test]
    fn restore_writes_an_older_version_back() {
        let db = Database::open_in_memory().unwrap();
        let (_keep, root, agent) = imported(&db);
        set_allowed(&db, &agent.id, true).unwrap();
        let new = edited(&agent.flow_yaml, TOTALS, "SELECT 5 AS total\n");
        let plan = plan(&db, &agent.id, &new).unwrap().unwrap();
        let updated = saved(&db, &agent, &new);
        assert_eq!(apply(&db, &updated, &plan), Sync::Written);
        let undone = db.restore_agent_version(&agent.id, 1).unwrap();
        assert_eq!(crate::projects::sync_saved(&db, &undone), Sync::Written);
        assert_eq!(text(&root, SQL), TOTALS);
        let redone = db.restore_agent_version(&agent.id, 2).unwrap();
        assert_eq!(crate::projects::sync_saved(&db, &redone), Sync::Written);
        assert_eq!(text(&root, SQL), "SELECT 5 AS total\n");
        let (run, _) = crate::projects::prepare_run(&db, db.get_agent(&agent.id).unwrap()).unwrap();
        assert_eq!(run.current_version, redone.current_version, "a run adds no version");
    }

    #[test]
    fn a_workflow_that_names_a_file_outside_the_project_is_never_written() {
        let db = Database::open_in_memory().unwrap();
        let (keep, root, agent) = imported(&db);
        set_allowed(&db, &agent.id, true).unwrap();
        // The workflow file now points outside the project (it could not be imported like this).
        let hostile = WORKFLOW.replace("../rules/style.md", "../../outside.md");
        std::fs::write(root.join(MAIN), hostile).unwrap();
        let new = edited(&agent.flow_yaml, "Write short sentences.\nEvery number has its source.\n", "Changed.\n");
        assert!(plan(&db, &agent.id, &new).is_err());
        assert!(!keep.path().join("outside.md").exists());
    }

    #[test]
    fn a_text_over_the_limit_is_refused() {
        let db = Database::open_in_memory().unwrap();
        let (_keep, _root, agent) = imported(&db);
        set_allowed(&db, &agent.id, true).unwrap();
        let new = edited(&agent.flow_yaml, TOTALS, &"x".repeat(LIMITS.sql_bytes + 1));
        assert!(plan(&db, &agent.id, &new).is_err());
    }
}
