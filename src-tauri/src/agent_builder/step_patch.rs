//! A change to an agent sent as the steps that change (a patch), not as the whole document again (item 370, stage 2).
//!
//! A change of an agent that exists (a chat change, a fix after the check against the request, their repair rounds) may
//! be answered with one fenced YAML block holding `replace_steps`, `add_steps`, `remove_steps`, `add_edges` and
//! `remove_edges` and no `graph:`. [`document_of`] puts it into the document the change starts from, by step `id`; the
//! result then goes through every check and mend of a draft like a whole document would. A reply with a whole document
//! is read as before, and a patch that does not apply (a step id that is not there) is a problem of the draft, said
//! back to the model like any other.

use std::sync::OnceLock;

use serde::Deserialize;
use serde_json::{Map, Value as Json};

const CONFIG: &str = include_str!("step_patch.yaml");

/// The keys a patch may hold.
const PATCH_KEYS: [&str; 5] = ["replace_steps", "add_steps", "remove_steps", "add_edges", "remove_edges"];

#[derive(Debug, Deserialize)]
struct Words {
    offer: String,
    patch_again: String,
}

fn words() -> &'static Words {
    static PARSED: OnceLock<Words> = OnceLock::new();
    PARSED.get_or_init(|| {
        serde_saphyr::from_str::<Words>(CONFIG).unwrap_or_else(|error| {
            log::error!("step_patch.yaml is not valid: {error}");
            Words { offer: String::new(), patch_again: String::new() }
        })
    })
}

/// `request` with the offer to answer with a patch, for a change of an agent that exists (`is_a_change`).
pub(super) fn with_patch_offer(request: String, is_a_change: bool) -> String {
    let offer = words().offer.trim();
    if !is_a_change || offer.is_empty() {
        return request;
    }
    format!("{}\n\n{offer}", request.trim_end())
}

/// The offer of a patch as a note of the first request of a change.
pub(super) fn offer_note() -> Option<String> {
    let offer = words().offer.trim();
    (!offer.is_empty()).then(|| offer.to_owned())
}

/// One fenced block of a reply read as a patch: its top keys are patch keys and it is not a workflow document. A key
/// that is not a patch key but holds nothing (`replace_steps_end: null`, item 374's turn 2) is left out.
fn patch_of_block(body: &str) -> Option<Map<String, Json>> {
    if body.lines().any(|line| line.starts_with("graph:")) {
        return None;
    }
    // The same mends as a whole document gets before it is read (round 32's p2 wrote `[items[*].status]`).
    let body = super::shape::quote_selector_lists(body.to_owned());
    let body = super::shape::quote_plain_text_values(body);
    let value: Json = serde_saphyr::from_str(&body).ok()?;
    let fields: Map<String, Json> = value
        .as_object()?
        .iter()
        .filter(|(key, value)| PATCH_KEYS.contains(&key.as_str()) || !value.is_null())
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    let is_patch = !fields.is_empty() && fields.keys().all(|key| PATCH_KEYS.contains(&key.as_str()));
    is_patch.then_some(fields)
}

/// The patch in a reply: every fenced block that is a patch ([`patch_of_block`]), joined in order. Item 374's turn 2
/// wrote one patch in two fences (the steps in the first, the `end` and the edges in the second): read alone, the
/// second fence added edges to steps that were in the first only.
fn patch_in(reply: &str) -> Option<Map<String, Json>> {
    let mut joined: Map<String, Json> = Map::new();
    for (_, body) in super::extract::fenced_bodies(reply) {
        let Some(patch) = patch_of_block(&body) else { continue };
        for (key, value) in patch {
            match (joined.get_mut(&key), value) {
                (Some(Json::Array(items)), Json::Array(more)) => items.extend(more),
                (Some(_), _) => {}
                (None, value) => {
                    joined.insert(key, value);
                }
            }
        }
    }
    (!joined.is_empty()).then_some(joined)
}

fn id_of(node: &Json) -> Option<&str> {
    node.get("id").and_then(Json::as_str)
}

/// The ids of `nodes`, for a sentence to the model.
fn step_ids(nodes: &[Json]) -> String {
    nodes.iter().filter_map(id_of).map(|id| format!("`{id}`")).collect::<Vec<_>>().join(", ")
}

fn edge_key(edge: &Json) -> Option<(String, String)> {
    Some((edge.get("source")?.as_str()?.to_owned(), edge.get("target")?.as_str()?.to_owned()))
}

fn list<'a>(patch: &'a Map<String, Json>, key: &str) -> Result<&'a [Json], String> {
    match patch.get(key) {
        None | Some(Json::Null) => Ok(&[]),
        Some(Json::Array(items)) => Ok(items),
        Some(_) => Err(format!("the patch's `{key}` is not a list")),
    }
}

/// The reader's words about a patch in `reply` that does not read as YAML (even after the mends a document gets): a
/// fenced block with no `graph:` whose lines start with a patch key. `None` when there is no such block.
pub(super) fn unreadable_patch(reply: &str) -> Option<String> {
    super::extract::fenced_bodies(reply).into_iter().find_map(|(_, body)| {
        if body.lines().any(|line| line.starts_with("graph:")) {
            return None;
        }
        let is_patch_like = body.lines().any(|line| PATCH_KEYS.iter().any(|key| line.starts_with(&format!("{key}:"))));
        if !is_patch_like {
            return None;
        }
        let body = super::shape::quote_plain_text_values(super::shape::quote_selector_lists(body));
        serde_saphyr::from_str::<Json>(&body).err().map(|error| {
            let words = error.to_string();
            words.lines().next().unwrap_or_default().chars().take(200).collect()
        })
    })
}

/// The request for the patch again, when [`unreadable_patch`] found one.
pub(super) fn patch_again_request(error: &str) -> String {
    words().patch_again.replace("{error}", error)
}

/// Applies `patch` to the workflow document `base`.
///
/// # Errors
/// A sentence for the model when a step to replace is not in the document and is not a whole step, or a step has no
/// `id`.
fn apply(base: &str, patch: &Map<String, Json>) -> Result<String, String> {
    let mut document: Json =
        serde_saphyr::from_str(base).map_err(|error| format!("the document cannot be read ({error})"))?;
    let graph = document.get_mut("graph").and_then(Json::as_object_mut).ok_or("the document has no `graph`")?;
    let mut nodes: Vec<Json> = graph.get("nodes").and_then(Json::as_array).cloned().unwrap_or_default();
    let mut edges: Vec<Json> = graph.get("edges").and_then(Json::as_array).cloned().unwrap_or_default();

    for step in list(patch, "replace_steps")? {
        let id = id_of(step).ok_or("a step of `replace_steps` has no `id`")?;
        match nodes.iter().position(|node| id_of(node) == Some(id)) {
            Some(at) => nodes[at] = step.clone(),
            // A whole step under a new id is a step the model adds (item 374's round 2: Flash-Lite answered "add a
            // `text-check`" with `replace_steps: [{id: check_uplift_pii, ...}]`, was told the step is not there, and
            // lost a round each time, five times in one build): it is added, and the checks judge it like any step.
            None if step.get("type").is_some() => {
                log::info!("`replace_steps` names step `{id}`, which the document does not have: it is added");
                nodes.push(step.clone());
            }
            None => {
                return Err(format!(
                    "`replace_steps` names step `{id}`, which is not in the document (its steps: {})",
                    step_ids(&nodes)
                ))
            }
        }
    }
    for id in list(patch, "remove_steps")? {
        let id = id.as_str().or_else(|| id_of(id)).ok_or("an item of `remove_steps` is not a step id")?;
        let before = nodes.len();
        nodes.retain(|node| id_of(node) != Some(id));
        if nodes.len() == before {
            // Already not there: what the model asked for holds (round 2 removed a check step another round had
            // already taken out, and was sent back for it).
            log::info!("`remove_steps` names step `{id}`, which the document does not have: nothing to remove");
            continue;
        }
        // The edges of a step taken out go with it.
        edges.retain(|edge| edge_key(edge).is_none_or(|(source, target)| source != id && target != id));
    }
    for step in list(patch, "add_steps")? {
        let id = id_of(step).ok_or("a step of `add_steps` has no `id`")?;
        // A step the document has already is the one the model means to change: a repair round patches the draft of
        // the round before, which holds the steps the model added there (item 374's turn 2 and round 33 sent them again
        // with `add_steps`, were told to use `replace_steps`, and a round was lost each time).
        match nodes.iter().position(|node| id_of(node) == Some(id)) {
            Some(at) => {
                log::info!("`add_steps` names step `{id}`, which the document has: it replaces that step");
                nodes[at] = step.clone();
            }
            None => nodes.push(step.clone()),
        }
    }
    for edge in list(patch, "remove_edges")? {
        let key = edge_key(edge).ok_or("an edge of `remove_edges` has no `source` and `target`")?;
        edges.retain(|known| edge_key(known).as_ref() != Some(&key));
    }
    for edge in list(patch, "add_edges")? {
        let key = edge_key(edge).ok_or("an edge of `add_edges` has no `source` and `target`")?;
        if !edges.iter().any(|known| edge_key(known).as_ref() == Some(&key)) {
            edges.push(edge.clone());
        }
    }
    graph.insert("nodes".to_owned(), Json::Array(nodes));
    graph.insert("edges".to_owned(), Json::Array(edges));
    serde_saphyr::to_string(&document).map_err(|error| format!("the patched document cannot be written ({error})"))
}

/// The document a reply makes from `base`: `None` when the reply holds no patch (it is read as a whole document, as
/// before) or there is no document to patch; `Some(Err)` with the problem when the patch does not apply.
pub(super) fn document_of(reply: &str, base: Option<&str>) -> Option<Result<String, String>> {
    let base = base?;
    let patch = patch_in(reply)?;
    Some(apply(base, &patch))
}

#[cfg(test)]
mod tests;
