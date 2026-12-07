//! Files for the agent's knowledge: documents the running agent looks things up in.
//!
//! The person chose "knowledge" for these files (a price list, a policy PDF). Before the draft
//! the app makes a knowledge base for them and adds each file as a source; the builder is told the
//! base's id and file names (never their text) and wires a `knowledge-retrieval` step to it with the
//! guide's usual shape. A draft without that step is sent back like any other problem. Indexing
//! starts once the agent exists, and a build that fails removes the base again.

use std::sync::Arc;

use serde_json::Value as Json;

use crate::error::AppResult;
use crate::knowledge::models::SourceKind;
use crate::knowledge::KnowledgeService;

/// A knowledge base the build fills with the person's files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnowledgeBaseRef {
    pub id: String,
    /// The file names the base holds, for the note.
    pub file_names: Vec<String>,
}

/// Longest part of the job's words in the base's first name.
const NAME_WORDS: usize = 6;

/// Makes the knowledge base and adds the files as sources. Nothing is indexed yet ([`start_indexing`]).
///
/// # Errors
/// `InvalidInput` from the knowledge service for a file that is missing or of a type it cannot read;
/// the base is removed again.
pub fn create_for_build(
    service: &KnowledgeService,
    description: &str,
    paths: &[String],
) -> AppResult<Option<KnowledgeBaseRef>> {
    if paths.is_empty() {
        return Ok(None);
    }
    let words: Vec<&str> = description.split_whitespace().take(NAME_WORDS).collect();
    let base = service
        .create_knowledge_base(&format!("Files for {}", words.join(" ")), "Files added while building an agent")?;
    let mut file_names = Vec::new();
    for path in paths {
        match service.add_source(&base.id, SourceKind::File, path) {
            Ok(source) => file_names.push(source.name),
            Err(error) => {
                if let Err(cleanup) = service.delete_knowledge_base(&base.id) {
                    log::warn!(
                        "could not remove the knowledge base {} of a build that did not start: {cleanup}",
                        base.id
                    );
                }
                return Err(error);
            }
        }
    }
    Ok(Some(KnowledgeBaseRef { id: base.id, file_names }))
}

/// A build that did not make an agent leaves no knowledge base behind.
pub fn discard(service: &KnowledgeService, base: &KnowledgeBaseRef) {
    if let Err(error) = service.delete_knowledge_base(&base.id) {
        log::warn!("could not remove the knowledge base {} of a failed build: {error}", base.id);
    }
}

/// Names the base after the agent and starts indexing the files in the background.
pub fn start_indexing(service: &Arc<KnowledgeService>, base: &KnowledgeBaseRef, agent_name: &str) {
    if let Err(error) = service.rename_knowledge_base(&base.id, &format!("{agent_name} knowledge")) {
        log::warn!("could not name the knowledge base {}: {error}", base.id);
    }
    service.spawn_sync(base.id.clone());
}

/// The note in the build request: which base to read and what it holds.
pub(super) fn request_note(base: &KnowledgeBaseRef) -> String {
    format!(
        "The person's own files are in the knowledge base `{}`: {}. Their text is not shown to you and must not be \
         copied into the agent. Add a `knowledge-retrieval` step with `dataset_ids: [\"{}\"]` before the step that \
         answers, as the knowledge guide describes, and say in your opening sentence that the agent looks things up \
         in these files.",
        base.id,
        base.file_names.join(", "),
        base.id
    )
}

/// The problem to send back when no `knowledge-retrieval` step reads the base; `None` when one does.
pub(super) fn problem(flow_yaml: &str, base: &KnowledgeBaseRef) -> Option<String> {
    let Ok(Json::Object(document)) = serde_saphyr::from_str::<Json>(flow_yaml) else { return None };
    let nodes = document.get("graph")?.get("nodes")?.as_array()?;
    let reads_base = nodes.iter().any(|node| {
        node.get("type").and_then(Json::as_str) == Some("knowledge-retrieval")
            && node
                .get("dataset_ids")
                .and_then(Json::as_array)
                .is_some_and(|ids| ids.iter().any(|id| id.as_str() == Some(base.id.as_str())))
    });
    if reads_base {
        return None;
    }
    Some(format!(
        "the person's files are in the knowledge base `{id}` but no `knowledge-retrieval` step reads it: add one with \
         `dataset_ids: [\"{id}\"]` and `query_variable_selector` set to the question, before the step that answers, \
         and pass its `result` to that step as the context",
        id = base.id
    ))
}

#[cfg(test)]
mod tests;
