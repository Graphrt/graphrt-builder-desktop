//! Splits a workflow document into a project folder, and joins it back: long SQL and long
//! instructions for the model become files (`metrics/*.sql`, `rules/*.md`), the way the Graphrt
//! reference project keeps them, so a business reader edits a rule without touching the logic.
//!
//! The builder keeps asking the model for one document. After the document passed the checks
//! the app calls [`split`]; before a revision it calls [`join`], so the model, the validators
//! and the trial run only ever see one document. Nothing here is used yet (the build and the
//! revision call it in later changes), hence the `allow(dead_code)`.
//!
//! - [`split`]: pure. Gives the document with `file:` references, the files, and the
//!   [`PathMap`] that makes file names stable across revisions.
//! - [`join`]: pure. The exact inverse for what [`split`] makes; also reads `file:` references
//!   a model wrote by itself. Prompt files are read by graphrt's own `prompt_files::inline`, so
//!   a joined document is what `graphrt run` reads from the folder.
//! - [`paths`]: the rules every file path must pass (no traversal, no absolute path, no hidden
//!   file), and how names are made.
//! - [`folder`]: the only module that touches the disk: reads and writes the files of a project
//!   folder, refusing symbolic links and anything outside the folder.
//!
//! Layout of a project (the same as a folder made by Import):
//!
//! ```text
//! graphrt.yaml
//! workflows/<name>.yaml      the logic; prompt files are named `../rules/<file>.md`
//! metrics/<name>.sql         one per long query; named as the project folder sees them
//! rules/<step>-<role>.md     instructions and style rules
//! ```
//!
//! What is split, and when (see `docs/plans` of the config split): a query of more than
//! [`SQL_MIN_LINES`] lines, a prompt message of more than [`PROMPT_MIN_CHARS`] characters or
//! [`PROMPT_MIN_LINES`] lines. A document becomes a project only when at least one SQL file
//! results, at least two files, or one file in an agent with a SQL step (a report agent: its
//! instructions are the report's rules). A long persona alone stays in the one document. A text that
//! was a file once stays a file (so a revision that shortens it does not move it around), and
//! a text with `<!-- -->` stays inline (graphrt strips those from prompt files, so the round
//! trip would change it). `hash_columns`, `columns`, `forbid` and `require` rules and inputs
//! never leave the workflow: the data contract and the personal-data guard stay visible there.
#![allow(dead_code)]

pub mod folder;
pub mod paths;

#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as Json};

pub use paths::PathProblem;

/// Folder of the main workflow inside the project; prompt files are named relative to it.
pub const WORKFLOW_DIR: &str = "workflows";
/// Folder of the SQL files.
pub const SQL_DIR: &str = "metrics";
/// Folder of the instruction files.
pub const RULES_DIR: &str = "rules";

/// A query of more than this many non-blank lines becomes a file.
pub const SQL_MIN_LINES: usize = 6;
/// A query of at least this many non-blank lines becomes a file too when another query of its step
/// is one: a revision that adds a five-line query beside five file queries leaves it in the
/// workflow otherwise, and the Source tab shows the step's SQL half in files and half inline.
pub const SIBLING_SQL_MIN_LINES: usize = 4;
/// A prompt message of more than this many characters becomes a file...
pub const PROMPT_MIN_CHARS: usize = 300;
/// ...and so does one of more than this many non-blank lines.
pub const PROMPT_MIN_LINES: usize = 8;

/// The node kind whose `sql` and `queries[].sql` are split.
const SQL_NODE_KIND: &str = "duckdb.query";

/// Size limits of a project made by the builder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Largest SQL file.
    pub sql_bytes: usize,
    /// Largest instruction file (the limit of a prompt file the project reader applies).
    pub rule_bytes: usize,
    /// All files together.
    pub total_bytes: usize,
    /// Most files.
    pub files: usize,
}

/// The limits of the builder's projects.
pub const LIMITS: Limits =
    Limits { sql_bytes: 256 * 1024, rule_bytes: 1024 * 1024, total_bytes: 20 * 1024 * 1024, files: 200 };

/// What kind of text a file holds, by the folder it is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    Sql,
    Rule,
}

impl FileKind {
    fn dir(self) -> &'static str {
        match self {
            Self::Sql => SQL_DIR,
            Self::Rule => RULES_DIR,
        }
    }

    fn extension(self) -> &'static str {
        match self {
            Self::Sql => "sql",
            Self::Rule => "md",
        }
    }

    fn max_bytes(self, limits: &Limits) -> usize {
        match self {
            Self::Sql => limits.sql_bytes,
            Self::Rule => limits.rule_bytes,
        }
    }

    fn word(self) -> &'static str {
        match self {
            Self::Sql => "SQL",
            Self::Rule => "instruction",
        }
    }
}

/// Which file each text went to, by the text's place in the document (`step/query/name`,
/// `step/prompt/system/0`). Kept per agent, it gives the same text the same file name in every
/// revision, so a per-file diff shows what changed and not a rename.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PathMap(pub BTreeMap<String, String>);

impl PathMap {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// Whether a document became a folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    /// One document, nothing split.
    Single,
    /// A main workflow and its files.
    Project,
}

/// The result of [`split`].
#[derive(Debug, Clone, PartialEq)]
pub struct Split {
    pub layout: Layout,
    /// The main workflow, with `file:` where a text was moved out.
    pub document: Json,
    /// Project path (`metrics/by_country.sql`) to the file's text, exactly as the document held it.
    pub files: BTreeMap<String, String>,
    /// To pass to the next [`split`] of this agent.
    pub path_map: PathMap,
}

/// Why a document cannot be split.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SplitError {
    #[error("this is not a workflow: it has no `graph.nodes`")]
    NotAWorkflow,
    #[error("the {kind} text of {place} is {bytes} bytes, more than the {max} bytes a file may hold")]
    FileTooLarge { kind: &'static str, place: String, bytes: usize, max: usize },
    #[error("the project would have {count} files, more than the {max} allowed")]
    TooManyFiles { count: usize, max: usize },
    #[error("the files of the project add up to {bytes} bytes, more than the {max} allowed")]
    TooBig { bytes: usize, max: usize },
}

/// Why a document cannot be joined.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum JoinError {
    #[error("this is not a workflow: it has no `graph.nodes`")]
    NotAWorkflow,
    #[error("the file `{reference}` cannot be used: {problem}")]
    Unsafe { reference: String, problem: PathProblem },
    #[error("the file `{reference}` is named in the workflow but is not in the project")]
    Missing { reference: String },
    #[error("`{reference}` must be a .{expected} file")]
    WrongKind { reference: String, expected: &'static str },
    #[error("the file `{path}` is {bytes} bytes, more than the {max} bytes allowed")]
    FileTooLarge { path: String, bytes: usize, max: usize },
    #[error("{0}")]
    PromptFile(String),
}

/// Where a text lives in the document and what it is.
struct Slot {
    /// JSON pointer to the object that holds the text (`.../queries/0`, `.../prompt_template/1`).
    owner: String,
    /// The place in words, stable across revisions (see [`PathMap`]).
    key: String,
    kind: FileKind,
    /// Name the file is made from.
    stem: String,
    /// A second choice of stem when the first is taken.
    fallback_stem: String,
    text: String,
}

impl Slot {
    fn field(&self) -> &'static str {
        match self.kind {
            FileKind::Sql => "sql",
            FileKind::Rule => "text",
        }
    }

    fn over_threshold(&self) -> bool {
        match self.kind {
            FileKind::Sql => non_blank_lines(&self.text) > SQL_MIN_LINES,
            FileKind::Rule => {
                self.text.chars().count() > PROMPT_MIN_CHARS || non_blank_lines(&self.text) > PROMPT_MIN_LINES
            }
        }
    }

    /// Texts that must stay in the document whatever their size.
    fn must_stay_inline(&self) -> bool {
        self.text.trim().is_empty()
            || self.text.contains('\0')
            // graphrt takes `<!-- ... -->` out of a prompt file, so a joined document would differ.
            || (self.kind == FileKind::Rule && self.text.contains("<!--"))
    }
}

/// The pointer of the step a text belongs to: its owner without the `/queries/<n>` part.
fn step_of(owner: &str) -> &str {
    owner.split("/queries/").next().unwrap_or(owner)
}

fn non_blank_lines(text: &str) -> usize {
    text.lines().filter(|line| !line.trim().is_empty()).count()
}

/// The config object of a node: its `data` when it has one, else the node itself.
fn config_pointer(node: &Json, node_pointer: &str) -> String {
    match node.get("data").is_some_and(Json::is_object) {
        true => format!("{node_pointer}/data"),
        false => node_pointer.to_owned(),
    }
}

fn nodes(document: &Json) -> Option<&Vec<Json>> {
    document.get("graph")?.get("nodes")?.as_array()
}

/// What a slot holds: the text itself, or the `file:` that names it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Holds {
    Text,
    Reference,
}

/// Every text that may become a file, in document order.
fn slots(document: &Json) -> Result<Vec<Slot>, SplitError> {
    slots_holding(document, Holds::Text)
}

/// A text of a document, or the file it was read from, with the place it has in the document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentSlot {
    /// The place, stable across revisions (`step/query/name`, `step/prompt/system/0`).
    pub key: String,
    pub kind: FileKind,
    /// JSON pointer to the object that holds it.
    pub owner: String,
    /// The text, or for [`reference_slots`] the `file:` as written.
    pub value: String,
}

/// Every text written in the document itself (of any size), with its place.
///
/// # Errors
/// [`SplitError::NotAWorkflow`].
pub fn text_slots(document: &Json) -> Result<Vec<DocumentSlot>, SplitError> {
    Ok(slots_holding(document, Holds::Text)?.into_iter().map(DocumentSlot::from).collect())
}

/// Every text the document reads from a file (`file:`), with its place; `value` is the reference as
/// written.
///
/// # Errors
/// [`SplitError::NotAWorkflow`].
pub fn reference_slots(document: &Json) -> Result<Vec<DocumentSlot>, SplitError> {
    Ok(slots_holding(document, Holds::Reference)?.into_iter().map(DocumentSlot::from).collect())
}

impl From<Slot> for DocumentSlot {
    fn from(slot: Slot) -> Self {
        Self { key: slot.key, kind: slot.kind, owner: slot.owner, value: slot.text }
    }
}

fn slots_holding(document: &Json, holds: Holds) -> Result<Vec<Slot>, SplitError> {
    let nodes = nodes(document).ok_or(SplitError::NotAWorkflow)?;
    let mut found = Vec::new();
    let mut seen_ids: BTreeMap<String, usize> = BTreeMap::new();
    for (index, node) in nodes.iter().enumerate() {
        let node_pointer = format!("/graph/nodes/{index}");
        let config_at = config_pointer(node, &node_pointer);
        let Some(config) = document.pointer(&config_at) else { continue };
        let id = node.get("id").and_then(Json::as_str).filter(|id| !id.trim().is_empty()).unwrap_or("step");
        // Two nodes with one id (invalid, but a draft may have it) still get distinct places.
        let count = seen_ids.entry(id.to_owned()).or_insert(0);
        *count += 1;
        let place = if *count == 1 { id.to_owned() } else { format!("{id}#{count}") };
        let kind = config.get("type").and_then(Json::as_str).or_else(|| node.get("type").and_then(Json::as_str));
        if kind == Some(SQL_NODE_KIND) {
            sql_slots(config, &config_at, &place, id, holds, &mut found);
        }
        prompt_slots(config, &config_at, &place, id, holds, &mut found);
    }
    Ok(found)
}

fn sql_slots(config: &Json, config_at: &str, place: &str, id: &str, holds: Holds, found: &mut Vec<Slot>) {
    if let Some(text) = sql_value(config, holds) {
        found.push(Slot {
            owner: config_at.to_owned(),
            key: format!("{place}/sql"),
            kind: FileKind::Sql,
            stem: id.to_owned(),
            fallback_stem: id.to_owned(),
            text: text.to_owned(),
        });
    }
    let Some(queries) = config.get("queries").and_then(Json::as_array) else { return };
    let mut seen_names: BTreeMap<String, usize> = BTreeMap::new();
    for (position, query) in queries.iter().enumerate() {
        let Some(text) = sql_value(query, holds) else { continue };
        let name = query.get("name").and_then(Json::as_str).filter(|name| !name.trim().is_empty());
        let label = name.map(str::to_owned).unwrap_or_else(|| format!("query{}", position + 1));
        let count = seen_names.entry(label.clone()).or_insert(0);
        *count += 1;
        let label = if *count == 1 { label } else { format!("{label}#{count}") };
        found.push(Slot {
            owner: format!("{config_at}/queries/{position}"),
            key: format!("{place}/query/{label}"),
            kind: FileKind::Sql,
            stem: name.map(str::to_owned).unwrap_or_else(|| format!("{id}_query{}", position + 1)),
            fallback_stem: format!("{id}_{}", name.unwrap_or("query")),
            text: text.to_owned(),
        });
    }
}

fn prompt_slots(config: &Json, config_at: &str, place: &str, id: &str, holds: Holds, found: &mut Vec<Slot>) {
    let mut push = |owner: String, key: String, stem: String, text: &str| {
        found.push(Slot { owner, key, kind: FileKind::Rule, fallback_stem: stem.clone(), stem, text: text.to_owned() });
    };
    match config.get("prompt_template") {
        Some(Json::Array(messages)) => {
            let mut per_role: BTreeMap<String, usize> = BTreeMap::new();
            for (position, message) in messages.iter().enumerate() {
                let role = message.get("role").and_then(Json::as_str).unwrap_or("message").to_owned();
                let nth = per_role.entry(role.clone()).or_insert(0);
                let this = *nth;
                *nth += 1;
                if let Some(text) = text_of(message, holds) {
                    let stem = match this {
                        0 => format!("{id}-{role}"),
                        n => format!("{id}-{role}-{}", n + 1),
                    };
                    push(
                        format!("{config_at}/prompt_template/{position}"),
                        format!("{place}/prompt/{role}/{this}"),
                        stem,
                        text,
                    );
                }
            }
        }
        Some(message @ Json::Object(_)) => {
            if let Some(text) = text_of(message, holds) {
                let role = message.get("role").and_then(Json::as_str).unwrap_or("message");
                push(
                    format!("{config_at}/prompt_template"),
                    format!("{place}/prompt/{role}/0"),
                    format!("{id}-{role}"),
                    text,
                );
            }
        }
        _ => {}
    }
    if let Some(message) = config.get("revise").and_then(|revise| revise.get("message")) {
        if let Some(text) = text_of(message, holds) {
            push(format!("{config_at}/revise/message"), format!("{place}/revise"), format!("{id}-revise"), text);
        }
    }
}

/// The `text` of a message that holds its text itself (not a `file`, not a bare string); for
/// [`Holds::Reference`] its `file` (when it has no `text`).
fn text_of(message: &Json, holds: Holds) -> Option<&str> {
    let fields = message.as_object()?;
    match holds {
        Holds::Text if fields.contains_key("file") => None,
        Holds::Text => fields.get("text")?.as_str(),
        Holds::Reference if fields.contains_key("text") => None,
        Holds::Reference => fields.get("file")?.as_str(),
    }
}

/// The `sql` of a step or query that holds its SQL itself; for [`Holds::Reference`] its `file`.
fn sql_value(spec: &Json, holds: Holds) -> Option<&str> {
    match holds {
        Holds::Text if spec.get("file").is_some() => None,
        Holds::Text => spec.get("sql")?.as_str(),
        Holds::Reference if spec.get("sql").is_some() => None,
        Holds::Reference => spec.get("file")?.as_str(),
    }
}

/// The places (`step/query/name`, `step/prompt/system/0`) of texts that pass the thresholds and
/// are still in the document, not in a file: what the split would move. Texts that must stay
/// inline (blank, `<!-- -->`) are not listed.
///
/// # Errors
/// [`SplitError::NotAWorkflow`].
pub fn long_inline_texts(document: &Json) -> Result<Vec<String>, SplitError> {
    Ok(slots(document)?
        .into_iter()
        .filter(|slot| !slot.must_stay_inline() && slot.over_threshold())
        .map(|slot| slot.key)
        .collect())
}

/// Splits `document` (see the module docs). `previous` is the [`PathMap`] of the last split of
/// this agent (empty for a new one): texts it names keep their file, even a text that has
/// become short.
///
/// # Errors
/// [`SplitError`] for something that is not a workflow, or a file or project over the limits.
/// The caller then keeps the one document.
pub fn split(document: &Json, previous: &PathMap) -> Result<Split, SplitError> {
    split_with_limits(document, previous, &LIMITS)
}

pub(crate) fn split_with_limits(document: &Json, previous: &PathMap, limits: &Limits) -> Result<Split, SplitError> {
    let all = slots(document)?;
    let is_file =
        |slot: &Slot| !slot.must_stay_inline() && (slot.over_threshold() || previous.0.contains_key(&slot.key));
    // The SQL steps that keep a query in a file: their shorter queries follow.
    let steps_with_files: BTreeSet<&str> = all
        .iter()
        .filter(|slot| slot.kind == FileKind::Sql && is_file(slot))
        .map(|slot| step_of(&slot.owner))
        .collect();
    let chosen: Vec<&Slot> = all
        .iter()
        .filter(|slot| {
            is_file(slot)
                || (slot.kind == FileKind::Sql
                    && !slot.must_stay_inline()
                    && non_blank_lines(&slot.text) >= SIBLING_SQL_MIN_LINES
                    && steps_with_files.contains(step_of(&slot.owner)))
        })
        .collect();
    let has_sql = chosen.iter().any(|slot| slot.kind == FileKind::Sql);
    let reads_data = has_data_step(document);
    let was_a_file = chosen.iter().any(|slot| previous.0.contains_key(&slot.key));
    if chosen.is_empty() || !(has_sql || reads_data || chosen.len() >= 2 || was_a_file) {
        return Ok(Split {
            layout: Layout::Single,
            document: document.clone(),
            files: BTreeMap::new(),
            path_map: PathMap::default(),
        });
    }
    let assigned = assign_paths(&chosen, previous);
    let mut out = document.clone();
    let mut files = BTreeMap::new();
    let mut path_map = BTreeMap::new();
    let mut total = 0_usize;
    for (slot, path) in chosen.iter().zip(&assigned) {
        let bytes = slot.text.len();
        let max = slot.kind.max_bytes(limits);
        if bytes > max {
            return Err(SplitError::FileTooLarge { kind: slot.kind.word(), place: slot.key.clone(), bytes, max });
        }
        total += bytes;
        let Some(Json::Object(owner)) = out.pointer_mut(&slot.owner) else { continue };
        owner.remove(slot.field());
        owner.insert("file".to_owned(), Json::String(reference_of(slot.kind, path)));
        files.insert(path.clone(), slot.text.clone());
        path_map.insert(slot.key.clone(), path.clone());
    }
    if files.len() > limits.files {
        return Err(SplitError::TooManyFiles { count: files.len(), max: limits.files });
    }
    if total > limits.total_bytes {
        return Err(SplitError::TooBig { bytes: total, max: limits.total_bytes });
    }
    Ok(Split { layout: Layout::Project, document: out, files, path_map: PathMap(path_map) })
}

/// Whether the agent has a SQL step over data (`duckdb.query`): a report agent. Its instructions
/// are the report's rules, so one long instruction is enough to make a project.
fn has_data_step(document: &Json) -> bool {
    nodes(document).is_some_and(|all| {
        all.iter().any(|node| {
            let config = node.get("data").filter(|data| data.is_object()).unwrap_or(node);
            config.get("type").and_then(Json::as_str).or_else(|| node.get("type").and_then(Json::as_str))
                == Some(SQL_NODE_KIND)
        })
    })
}

/// How the document names a file: prompt files relative to the workflow, SQL files relative to
/// the project folder (the way graphrt and the duckdb plugin read them).
fn reference_of(kind: FileKind, path: &str) -> String {
    match kind {
        FileKind::Rule => format!("../{path}"),
        FileKind::Sql => path.to_owned(),
    }
}

/// One path per chosen slot: the paths of [`PathMap`] first, so a new text never takes the name
/// of one that stays, then new names.
fn assign_paths(chosen: &[&Slot], previous: &PathMap) -> Vec<String> {
    let mut taken: BTreeSet<String> = BTreeSet::new();
    let mut result: Vec<Option<String>> = vec![None; chosen.len()];
    for (position, slot) in chosen.iter().enumerate() {
        let Some(path) = previous.0.get(&slot.key) else { continue };
        if paths::is_name_for(slot.kind, path) && taken.insert(path.clone()) {
            result[position] = Some(path.clone());
        }
    }
    for (position, slot) in chosen.iter().enumerate() {
        if result[position].is_some() {
            continue;
        }
        let path = paths::fresh_path(slot.kind, &slot.stem, &slot.fallback_stem, &taken);
        taken.insert(path.clone());
        result[position] = Some(path);
    }
    result.into_iter().flatten().collect()
}

/// Joins `document` with its `files` (project path to text): every `file:` of a prompt message
/// is read by graphrt's own `prompt_files::inline` and every `file:` of a SQL step becomes its
/// `sql`. Does what [`split`] undid; `join(split(d).document, split(d).files)` is `d`.
///
/// # Errors
/// [`JoinError`]: a path that is not safe, a file that is not in `files`, a file of the wrong
/// kind or over the limits.
pub fn join(document: &Json, files: &BTreeMap<String, String>) -> Result<Json, JoinError> {
    join_with_limits(document, files, &LIMITS)
}

pub(crate) fn join_with_limits(
    document: &Json,
    files: &BTreeMap<String, String>,
    limits: &Limits,
) -> Result<Json, JoinError> {
    if nodes(document).is_none() {
        return Err(JoinError::NotAWorkflow);
    }
    let mut out = document.clone();
    // Prompt files: graphrt's reader, with the files of the project as its disk.
    // `inline` takes a `Fn` and only gives messages back, so the first typed failure is kept in a cell.
    let first_failure = std::cell::RefCell::new(None::<JoinError>);
    let reader = |reference: &str| -> Result<String, String> {
        read_reference(FileKind::Rule, WORKFLOW_DIR, reference, files, limits).map_err(|error| {
            let message = error.to_string();
            first_failure.borrow_mut().get_or_insert(error);
            message
        })
    };
    let problems = graphrt_core::prompt_files::inline(&mut out, Some(&reader));
    if let Some(error) = first_failure.into_inner() {
        return Err(error);
    }
    if let Some(problem) = problems.first() {
        return Err(JoinError::PromptFile(problem.message.clone()));
    }
    // SQL files.
    let count = nodes(&out).map_or(0, Vec::len);
    for index in 0..count {
        let node_pointer = format!("/graph/nodes/{index}");
        let Some(node) = out.pointer(&node_pointer) else { continue };
        let config_at = config_pointer(node, &node_pointer);
        let Some(config) = out.pointer(&config_at) else { continue };
        let kind = config.get("type").and_then(Json::as_str).or_else(|| node.get("type").and_then(Json::as_str));
        if kind != Some(SQL_NODE_KIND) {
            continue;
        }
        let query_count = config.get("queries").and_then(Json::as_array).map_or(0, Vec::len);
        join_sql_at(&mut out, &config_at, files, limits)?;
        for position in 0..query_count {
            join_sql_at(&mut out, &format!("{config_at}/queries/{position}"), files, limits)?;
        }
    }
    Ok(out)
}

/// Replaces `file` by `sql` in the object at `pointer`, when it has a `file`.
fn join_sql_at(
    document: &mut Json,
    pointer: &str,
    files: &BTreeMap<String, String>,
    limits: &Limits,
) -> Result<(), JoinError> {
    let Some(Json::Object(owner)) = document.pointer_mut(pointer) else { return Ok(()) };
    let Some(reference) = owner.get("file").and_then(Json::as_str).map(str::to_owned) else { return Ok(()) };
    let text = read_reference(FileKind::Sql, "", &reference, files, limits)?;
    replace_file_with_sql(owner, text);
    Ok(())
}

fn replace_file_with_sql(owner: &mut Map<String, Json>, text: String) {
    owner.remove("file");
    owner.insert("sql".to_owned(), Json::String(text));
}

/// The text of the file `reference` names (relative to `base`), checked.
fn read_reference(
    kind: FileKind,
    base: &str,
    reference: &str,
    files: &BTreeMap<String, String>,
    limits: &Limits,
) -> Result<String, JoinError> {
    let path = paths::resolve(base, reference)
        .map_err(|problem| JoinError::Unsafe { reference: reference.to_owned(), problem })?;
    if !path.ends_with(&format!(".{}", kind.extension())) {
        return Err(JoinError::WrongKind { reference: reference.to_owned(), expected: kind.extension() });
    }
    let text = files.get(&path).ok_or_else(|| JoinError::Missing { reference: reference.to_owned() })?;
    let max = kind.max_bytes(limits);
    if text.len() > max {
        return Err(JoinError::FileTooLarge { path, bytes: text.len(), max });
    }
    Ok(text.clone())
}

/// The project paths a document names with `file:` (prompt files and SQL files), so a caller
/// reads exactly those from the folder. Paths that are not safe are an error.
///
/// # Errors
/// [`JoinError::Unsafe`] or [`JoinError::NotAWorkflow`].
pub fn referenced_files(document: &Json) -> Result<Vec<String>, JoinError> {
    let all = nodes(document).ok_or(JoinError::NotAWorkflow)?;
    let mut found = BTreeSet::new();
    let mut note = |base: &str, reference: &str| -> Result<(), JoinError> {
        let path = paths::resolve(base, reference)
            .map_err(|problem| JoinError::Unsafe { reference: reference.to_owned(), problem })?;
        found.insert(path);
        Ok(())
    };
    for (index, node) in all.iter().enumerate() {
        let config_at = config_pointer(node, &format!("/graph/nodes/{index}"));
        let Some(config) = document.pointer(&config_at) else { continue };
        let kind = config.get("type").and_then(Json::as_str).or_else(|| node.get("type").and_then(Json::as_str));
        if kind == Some(SQL_NODE_KIND) {
            if let Some(reference) = config.get("file").and_then(Json::as_str) {
                note("", reference)?;
            }
            for query in config.get("queries").and_then(Json::as_array).into_iter().flatten() {
                if let Some(reference) = query.get("file").and_then(Json::as_str) {
                    note("", reference)?;
                }
            }
        }
        let messages: Vec<&Json> = match config.get("prompt_template") {
            Some(Json::Array(messages)) => messages.iter().collect(),
            Some(message @ Json::Object(_)) => vec![message],
            _ => Vec::new(),
        };
        let revise = config.get("revise").and_then(|revise| revise.get("message"));
        for message in messages.into_iter().chain(revise) {
            if let Some(reference) = message.get("file").and_then(Json::as_str) {
                note(WORKFLOW_DIR, reference)?;
            }
        }
    }
    Ok(found.into_iter().collect())
}
