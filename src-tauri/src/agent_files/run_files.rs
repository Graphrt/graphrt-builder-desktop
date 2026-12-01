//! The files a run made, for the Run result screen.
//!
//! Which files a run shows: the ones in the run's outputs (the `end` node), because the
//! workflow author chose them. A run whose outputs hold none shows the files its steps
//! made (the `files` output of `agent` and `tool` steps), in the order they finished.
//! Every reference is looked up in the agent's workspace before it becomes a card.
//!
//! Plugins that write local files (`pptx-template.fill`, `excel-csv.write`, ...) report an
//! absolute path instead of a file value. A path that lies in the agent's folder counts as
//! the reference of that workspace file (a step's outputs, or the run's), except files below
//! `uploads/`, which the person gave the run. It is still looked up in the workspace, so a
//! path that leaves the folder (`..`, a link) names nothing.

use std::path::{Component, Path};

use graphrt_files::REFERENCE_SCHEME;
use serde_json::Value as Json;

use super::cards::{cards_for_references, workspace_references_in, FileCard};
use super::intake::UPLOADS_DIR;
use super::AgentFiles;
use crate::error::AppResult;

/// Output of `agent`, `tool` and `answer` steps holding the files they made.
const STEP_FILES_OUTPUT: &str = "files";
/// How deep step outputs are searched for paths in the agent's folder.
const MAX_PATH_SEARCH_DEPTH: usize = 6;

/// The `workspace:` references a run's stored events hold (see the module docs).
pub fn references_in_run_events<'a>(events: impl IntoIterator<Item = &'a Json>) -> Vec<String> {
    references_with_folder(events, None)
}

/// [`references_in_run_events`], plus the files plugin steps saved in `folder`, the agent's
/// folder (see the module docs).
fn references_with_folder<'a>(events: impl IntoIterator<Item = &'a Json>, folder: Option<&Path>) -> Vec<String> {
    let mut from_outputs = Vec::new();
    let mut from_steps: Vec<String> = Vec::new();
    for event in events {
        let outputs = event.get("outputs");
        match event.get("type").and_then(Json::as_str) {
            Some("run_succeeded") => {
                from_outputs = outputs.map(workspace_references_in).unwrap_or_default();
                if let (Some(outputs), Some(folder)) = (outputs, folder) {
                    add_new(&mut from_outputs, saved_files_in(outputs, folder));
                }
            }
            Some("node_succeeded") => {
                let step_files = outputs.and_then(|outputs| outputs.get(STEP_FILES_OUTPUT));
                add_new(&mut from_steps, step_files.map(workspace_references_in).unwrap_or_default());
                if let (Some(outputs), Some(folder)) = (outputs, folder) {
                    add_new(&mut from_steps, saved_files_in(outputs, folder));
                }
            }
            _ => {}
        }
    }
    if from_outputs.is_empty() {
        from_steps
    } else {
        from_outputs
    }
}

fn add_new(references: &mut Vec<String>, found: Vec<String>) {
    for reference in found {
        if !references.contains(&reference) {
            references.push(reference);
        }
    }
}

/// The references of the files below `folder` (not below `uploads/`) whose absolute paths
/// `value` holds, in order.
fn saved_files_in(value: &Json, folder: &Path) -> Vec<String> {
    let mut references = Vec::new();
    collect_saved_files(value, folder, MAX_PATH_SEARCH_DEPTH, &mut references);
    references
}

fn collect_saved_files(value: &Json, folder: &Path, depth_left: usize, references: &mut Vec<String>) {
    if depth_left == 0 {
        return;
    }
    match value {
        Json::String(text) => {
            if let Some(reference) = reference_of_path(text, folder) {
                if !references.contains(&reference) {
                    references.push(reference);
                }
            }
        }
        Json::Array(items) => {
            items.iter().for_each(|item| collect_saved_files(item, folder, depth_left - 1, references))
        }
        Json::Object(fields) => {
            fields.values().for_each(|field| collect_saved_files(field, folder, depth_left - 1, references));
        }
        _ => {}
    }
}

/// `workspace:reports/deck.pptx` for `<folder>/reports/deck.pptx`: an existing file, links
/// resolved, inside `folder` and not below `uploads/`.
fn reference_of_path(text: &str, folder: &Path) -> Option<String> {
    let path = Path::new(text);
    if !path.is_absolute() {
        return None;
    }
    let real = std::fs::canonicalize(path).ok()?;
    let relative = real.strip_prefix(folder).ok()?;
    let mut parts = Vec::new();
    for component in relative.components() {
        match component {
            Component::Normal(part) => parts.push(part.to_str()?.to_owned()),
            _ => return None,
        }
    }
    if parts.is_empty() || parts.first().is_some_and(|first| first == UPLOADS_DIR) {
        return None;
    }
    Some(format!("{REFERENCE_SCHEME}{}", parts.join("/")))
}

impl AgentFiles {
    /// The cards of the files a run of `agent_id` made, from its stored events.
    ///
    /// # Errors
    /// `Internal` when the agent's folder cannot be opened.
    pub async fn run_file_cards<'a>(
        &self,
        agent_id: &str,
        events: impl IntoIterator<Item = &'a Json>,
    ) -> AppResult<Vec<FileCard>> {
        let folder = self.existing_agent_folder(agent_id);
        let references = references_with_folder(events, folder.as_deref());
        match self.existing_agent_workspace(agent_id)? {
            Some(view) => Ok(cards_for_references(&view, &references).await),
            None => Ok(Vec::new()),
        }
    }
}
