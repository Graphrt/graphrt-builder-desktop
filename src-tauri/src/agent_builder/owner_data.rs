//! Data the owner of an agent wrote is not data of the agent's users.
//!
//! The guards of personal data (`text-check` before a model, `pii_guard: block` on it) exist to keep what the users of
//! an agent hand in (their files, the messages of their customers) away from the model. Item 378's rerun 8 shows the app
//! turning them on the owner's own data: the table `config/settings.csv` the app made from the request (the address
//! that gets the report) was put behind a `text-check` that stops on any email, and the FAQ of a shop (its WhatsApp number
//! and its email, which the answers must give) stopped every answer of the chatbot because the engine's guard checks the
//! whole model input, the retrieved context included (10 of 12 answers empty in uc02, 3 rounds in a row).
//!
//! What counts as the owner's: a step that reads only the files the app made for the owner (`config/settings.csv`,
//! `config/markets.csv`), and the context a `knowledge-retrieval` step finds in the knowledge the owner attached. What
//! counts as the user's stays as guarded as before: the people's files, their messages, anything a step of the document
//! computed from them.
//!
//! The guard of the engine cannot tell the two apart (it has no option to leave a message or the context out), so for a
//! model step that reads the owner's data and the user's message in one request the app takes the engine's guard off and
//! puts the check on the user's text instead: the message after `pii-mask`, or the message itself when it is not masked.
//! A step that reads anything of the user the app cannot check one by one (the history of the conversation, `sys.query`, a
//! step's output) keeps `pii_guard: block` as it was.

use std::sync::LazyLock;

use regex::Regex;
use serde_json::{json, Value as Json};

use super::{markets, settings_table};

const MASK_KIND: &str = "pii-mask.mask";
const RETRIEVAL_KIND: &str = "knowledge-retrieval";
const MODEL_KINDS: [&str; 4] = ["llm", "agent", "question-classifier", "parameter-extractor"];

fn text_of(node: &Json, key: &str) -> Option<String> {
    node.get(key).and_then(Json::as_str).map(str::to_owned)
}

fn kind_of(node: &Json) -> Option<&str> {
    node.get("type").and_then(Json::as_str)
}

/// Whether `node` is a model step (a step that sends what it reads to a model).
pub(super) fn is_model_step(node: &Json) -> bool {
    kind_of(node).is_some_and(|kind| MODEL_KINDS.contains(&kind))
}

/// Whether `node` reads only the owner's files (`config/settings.csv`, `config/markets.csv`): a `duckdb.query` whose
/// tables are all such files, and none of them rows of another step.
///
/// @example a step with `tables: { settings: { path: config/settings.csv } }` is the owner's
/// @example a step that also reads `rows: "{{#read.data.rows#}}"` is not
pub(super) fn is_owner_source(node: &Json) -> bool {
    if kind_of(node) != Some("duckdb.query") {
        return false;
    }
    let Some(tables) = node.get("tables").and_then(Json::as_object).filter(|tables| !tables.is_empty()) else {
        return false;
    };
    tables.values().all(|table| {
        table.get("rows").is_none()
            && table
                .get("path")
                .and_then(Json::as_str)
                .is_some_and(|path| path == settings_table::PATH || path == markets::PATH)
    })
}

/// Whether the step `id` of `nodes` is a step of the owner's data ([`is_owner_source`]).
pub(super) fn is_owner_source_id(nodes: &[Json], id: &str) -> bool {
    nodes.iter().any(|node| node.get("id").and_then(Json::as_str) == Some(id) && is_owner_source(node))
}

static TEMPLATE: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"\{\{#([^#}]+)#\}\}").ok());

/// The first names of the references (`{{#first.rest#}}`) in the strings of `value`, and of the selectors that
/// are the values of `context`, `variable_selector` and `text`.
fn reference_roots(value: &Json, roots: &mut Vec<String>) {
    match value {
        Json::String(text) => {
            if let Some(pattern) = TEMPLATE.as_ref() {
                for found in pattern.captures_iter(text) {
                    let reference = found.get(1).map_or("", |m| m.as_str());
                    let root = reference.split('.').next().unwrap_or_default().trim();
                    if !root.is_empty() && !roots.iter().any(|known| known == root) {
                        roots.push(root.to_owned());
                    }
                }
            }
        }
        Json::Array(items) => items.iter().for_each(|item| reference_roots(item, roots)),
        Json::Object(fields) => fields.values().for_each(|item| reference_roots(item, roots)),
        _ => {}
    }
}

/// The step the context of `model` comes from (`context: { enabled: true, variable_selector: [look_up, result] }`).
fn context_step(model: &Json) -> Option<String> {
    let context = model.get("context")?;
    if context.get("enabled").and_then(Json::as_bool) != Some(true) {
        return None;
    }
    context.get("variable_selector")?.as_array()?.first()?.as_str().map(str::to_owned)
}

/// What a model step reads, sorted by whose data it is.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Reads {
    /// Reads the owner's data: a knowledge retrieval, the owner's files.
    pub owner: bool,
    /// The `pii-mask` steps whose output it reads.
    pub masks: Vec<String>,
    /// Reads something of the user's that the app cannot check by itself.
    pub unchecked_user_data: bool,
}

/// What the model step `model` reads, in `nodes`.
pub(super) fn reads_of(model: &Json, nodes: &[Json]) -> Reads {
    let mut reads = Reads::default();
    let mut roots = Vec::new();
    reference_roots(model, &mut roots);
    if let Some(step) = context_step(model) {
        if !roots.contains(&step) {
            roots.push(step);
        }
    }
    let assigns = nodes.iter().any(|node| matches!(kind_of(node), Some("assigner" | "variable-assigner")));
    let own_id = text_of(model, "id");
    for root in roots {
        if own_id.as_deref() == Some(root.as_str()) {
            continue;
        }
        match root.as_str() {
            // What the document declares (`env`): the owner's.
            "env" => {}
            "context" => {
                let from_owner = context_step(model)
                    .and_then(|step| {
                        nodes.iter().find(|node| node.get("id").and_then(Json::as_str) == Some(step.as_str()))
                    })
                    .is_some_and(|node| kind_of(node) == Some(RETRIEVAL_KIND) || is_owner_source(node));
                if from_owner {
                    reads.owner = true;
                } else {
                    reads.unchecked_user_data = true;
                }
            }
            // The start inputs and `sys.query`, `sys.history`, `sys.files`: what the user hands in, unmasked.
            "start" | "sys" | "each" => reads.unchecked_user_data = true,
            // A conversation variable nothing writes holds what the document declared.
            "conversation" => {
                if assigns {
                    reads.unchecked_user_data = true;
                }
            }
            id => match nodes.iter().find(|node| node.get("id").and_then(Json::as_str) == Some(id)) {
                Some(node) if kind_of(node) == Some(MASK_KIND) => reads.masks.push(id.to_owned()),
                Some(node) if kind_of(node) == Some(RETRIEVAL_KIND) || is_owner_source(node) => reads.owner = true,
                _ => reads.unchecked_user_data = true,
            },
        }
    }
    // The history of the conversation is sent with every request of a step that has `memory`.
    if model.get("memory").is_some() {
        reads.unchecked_user_data = true;
    }
    reads
}

/// Whether the engine's guard of `model` can be replaced by checks of the user's text: it reads the owner's data, every
/// text of the user it reads goes through a `pii-mask` step, and it reads nothing else of the user's.
pub(super) fn guard_can_move_to_the_user_text(model: &Json, nodes: &[Json]) -> bool {
    let reads = reads_of(model, nodes);
    reads.owner && !reads.unchecked_user_data && !reads.masks.is_empty()
}

/// The rules of the check of the user's text after masking: what the engine's guard stops on, by the same shapes.
pub(crate) fn forbid_rules() -> Json {
    json!([
        { "detect": "email" },
        { "detect": "phone" },
        { "name": "local_phone", "pattern": r"(?:\b0|\b62[ .\-]?)8[0-9]{1,2}(?:[ .\-]?[0-9]){7,10}\b" },
        { "name": "long_number", "pattern": r"[0-9](?:[ \-]?[0-9]){12,18}" },
        { "name": "npwp", "pattern": r"\b[0-9]{2}\.[0-9]{3}\.[0-9]{3}\.[0-9]-[0-9]{3}\.[0-9]{3}\b" },
    ])
}

/// Puts a `text-check` that stops the run on personal data between the `pii-mask` step `mask` and the model step `model`
/// (`mask` → check → `model`): tokens such as `[EMAIL_1]` pass, a number or an address the masking missed does not.
/// `false` when there is no edge from `mask` to `model` to put it on; `true` also when the check is already there.
pub(super) fn check_masked_text(nodes: &mut Vec<Json>, edges: &mut Vec<Json>, mask: &str, model: &str) -> bool {
    let check_id = format!("{mask}_check");
    let on_edge = |edge: &Json| {
        edge.get("source").and_then(Json::as_str) == Some(mask)
            && edge.get("target").and_then(Json::as_str) == Some(model)
            && edge.get("handle").is_none()
    };
    // A second pass (a revision) finds the check where the first one put it.
    if nodes.iter().any(|node| node.get("id").and_then(Json::as_str) == Some(check_id.as_str())) {
        return true;
    }
    let Some(at) = edges.iter().position(on_edge) else { return false };
    let mut check = json!({
        "id": check_id,
        "type": "text-check",
        "title": "Make sure no personal data is left after masking",
        "text": [mask, "data"],
        "forbid": forbid_rules(),
        "on_fail": "error",
    });
    if let Some(parent) = nodes
        .iter()
        .find(|node| node.get("id").and_then(Json::as_str) == Some(mask))
        .and_then(|node| node.get("parent").cloned())
    {
        check["parent"] = parent;
    }
    edges[at] = json!({ "source": mask, "target": check_id });
    edges.push(json!({ "source": check_id, "target": model }));
    nodes.push(check);
    true
}

/// `flow_yaml` without the `text-check` steps over the owner's own files: an agent saved before this rule (or a draft
/// the model made after a message of the old rule) stops on the address its own settings hold. The step is taken out and
/// what came before it goes straight to what came after. A check that something reads the output of, or that has an
/// edge with a handle, stays. Unchanged when there is none or the document cannot be read or written back.
pub(super) fn drop_owner_checks(flow_yaml: String) -> String {
    let Ok(Json::Object(mut document)) = serde_saphyr::from_str::<Json>(&flow_yaml) else { return flow_yaml };
    let Some(graph) = document.get_mut("graph").and_then(Json::as_object_mut) else { return flow_yaml };
    let mut nodes: Vec<Json> = graph.get("nodes").and_then(Json::as_array).cloned().unwrap_or_default();
    let mut edges: Vec<Json> = graph.get("edges").and_then(Json::as_array).cloned().unwrap_or_default();
    let end = |edge: &Json, name: &str| edge.get(name).and_then(Json::as_str).map(str::to_owned);
    let doomed: Vec<String> = nodes
        .iter()
        .filter(|node| kind_of(node) == Some("text-check"))
        .filter(|node| {
            node.get("text")
                .and_then(Json::as_array)
                .and_then(|selector| selector.first())
                .and_then(Json::as_str)
                .is_some_and(|root| is_owner_source_id(&nodes, root))
        })
        .filter_map(|node| text_of(node, "id"))
        .filter(|id| {
            let read = format!("{{{{#{id}.");
            let selector = format!("[\"{id}\"");
            let handles = edges
                .iter()
                .filter(|edge| {
                    end(edge, "source").as_deref() == Some(id.as_str())
                        || end(edge, "target").as_deref() == Some(id.as_str())
                })
                .any(|edge| edge.get("handle").is_some());
            let read_by_a_step = nodes.iter().any(|node| {
                text_of(node, "id").as_deref() != Some(id.as_str()) && {
                    let text = node.to_string();
                    text.contains(&read) || text.contains(&selector)
                }
            });
            !handles && !read_by_a_step
        })
        .collect();
    if doomed.is_empty() {
        return flow_yaml;
    }
    for id in &doomed {
        let before: Vec<String> = edges
            .iter()
            .filter(|edge| end(edge, "target").as_deref() == Some(id.as_str()))
            .filter_map(|edge| end(edge, "source"))
            .collect();
        let after: Vec<String> = edges
            .iter()
            .filter(|edge| end(edge, "source").as_deref() == Some(id.as_str()))
            .filter_map(|edge| end(edge, "target"))
            .collect();
        edges.retain(|edge| {
            end(edge, "source").as_deref() != Some(id.as_str()) && end(edge, "target").as_deref() != Some(id.as_str())
        });
        for source in &before {
            for target in &after {
                let joined = json!({ "source": source, "target": target });
                if !edges.contains(&joined) {
                    edges.push(joined);
                }
            }
        }
        nodes.retain(|node| text_of(node, "id").as_deref() != Some(id.as_str()));
    }
    graph.insert("nodes".into(), Json::Array(nodes));
    graph.insert("edges".into(), Json::Array(edges));
    match serde_saphyr::to_string(&Json::Object(document)) {
        Ok(yaml) => {
            log::info!("{} check(s) of the owner's own settings taken out", doomed.len());
            yaml
        }
        Err(error) => {
            log::warn!("could not write the document back after taking out checks of the owner's settings: {error}");
            flow_yaml
        }
    }
}

#[cfg(test)]
mod tests;
