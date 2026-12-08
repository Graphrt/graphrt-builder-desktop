//! A check step the model cannot write in a form that runs is left out, and the person is told.
//!
//! Round 18's first p2 build sent one error back six times (a `rule-check` that did not read) and ended with a
//! question the person could not answer and no agent. A check is a safety step, not the job: when the model returns
//! the same problem about one, the app takes that step out (its way in leads to what came after it), says which one
//! and why in `broken_check.yaml`, and the build goes on with the rest. Only a step that checks (`rule-check`,
//! `text-check`) is left out this way; a step that does the work is still the model's to repair.

use std::sync::OnceLock;

use serde::Deserialize;
use serde_json::Value as Json;

use super::language::Language;

/// Step types that only check what other steps made.
const CHECKS: [&str; 2] = ["rule-check", "text-check"];

#[derive(Debug, Deserialize)]
struct Words {
    left_out: String,
    unconnected: String,
}

#[derive(Debug, Deserialize)]
struct Texts {
    en: Words,
    id: Words,
}

fn words(language: Language) -> &'static Words {
    static PARSED: OnceLock<Texts> = OnceLock::new();
    let texts = PARSED.get_or_init(|| {
        serde_saphyr::from_str::<Texts>(include_str!("broken_check.yaml")).expect("broken_check.yaml is valid")
    });
    if language == Language::Indonesian {
        &texts.id
    } else {
        &texts.en
    }
}

/// The step ids the problem names as a check: `` node `validate_numbers` (rule-check) ``.
fn named_checks(problem: &str) -> Vec<String> {
    let mut found = Vec::new();
    for kind in CHECKS {
        let mark = format!(" ({kind})");
        let mut rest = problem;
        while let Some(at) = rest.find(&mark) {
            let before = &rest[..at];
            if let Some(name) = before.strip_suffix('`').and_then(|text| text.rsplit('`').next()) {
                if !name.is_empty() && !found.contains(&name.to_owned()) {
                    found.push(name.to_owned());
                }
            }
            rest = &rest[at + mark.len()..];
        }
    }
    found
}

/// `flow_yaml` without the check steps `problem` names, their way in leading on to the steps after them, and the
/// sentence for the person; `None` when the problem names no check step the document has.
pub(super) fn leave_out(flow_yaml: &str, problem: &str, language: Language) -> Option<(String, String)> {
    let named = named_checks(problem);
    if named.is_empty() {
        return None;
    }
    let mut document = serde_saphyr::from_str::<Json>(flow_yaml).ok()?;
    let graph = document.get_mut("graph")?.as_object_mut()?;
    let nodes = graph.get_mut("nodes")?.as_array_mut()?;
    let mut removed: Vec<(String, String)> = Vec::new();
    for id in &named {
        let Some(at) = nodes.iter().position(|node| node.get("id").and_then(Json::as_str) == Some(id)) else {
            continue;
        };
        let kind = nodes[at].get("type").and_then(Json::as_str).unwrap_or_default();
        if !CHECKS.contains(&kind) {
            continue;
        }
        let title = nodes[at].get("title").and_then(Json::as_str).unwrap_or(id).to_owned();
        nodes.remove(at);
        removed.push((id.clone(), title));
    }
    if removed.is_empty() {
        return None;
    }
    for (id, _) in &removed {
        join_around(graph, id);
    }
    let yaml = serde_saphyr::to_string(&document).ok()?;
    let steps = removed.iter().map(|(id, title)| format!("\"{title}\" ({id})")).collect::<Vec<_>>().join(", ");
    Some((yaml, words(language).left_out.replace("{steps}", &steps)))
}

/// `flow_yaml` without the steps that no edge touches (a step that is not `start` or `end`, not in a loop body, and
/// that no other step reads), and the sentence for the person. Such a step can never run: the model left it behind
/// when it meant to remove or replace it (round 18's p2 said twice that it removed one). `None` when there is none.
pub(super) fn drop_unconnected(flow_yaml: &str, language: Language) -> Option<(String, String)> {
    let mut document = serde_saphyr::from_str::<Json>(flow_yaml).ok()?;
    let graph = document.get_mut("graph")?.as_object_mut()?;
    let edges = graph.get("edges")?.as_array()?.clone();
    if edges.is_empty() {
        return None;
    }
    let nodes = graph.get_mut("nodes")?.as_array_mut()?;
    let touched = |id: &str| {
        edges.iter().any(|edge| {
            edge.get("source").and_then(Json::as_str) == Some(id)
                || edge.get("target").and_then(Json::as_str) == Some(id)
        })
    };
    let all = nodes.clone();
    let is_read = |id: &str| {
        all.iter().any(|other| {
            other.get("id").and_then(Json::as_str) != Some(id)
                && (other.to_string().contains(&format!("#{id}.")) || other.to_string().contains(&format!("\"{id}\"")))
        })
    };
    let mut removed: Vec<(String, String)> = Vec::new();
    nodes.retain(|node| {
        let id = node.get("id").and_then(Json::as_str).unwrap_or_default();
        let kind = node.get("type").and_then(Json::as_str).unwrap_or_default();
        let loose = !id.is_empty()
            && !matches!(kind, "start" | "end" | "iteration-start" | "loop-start")
            && node.get("parent").is_none()
            && !touched(id)
            && !is_read(id);
        if loose {
            let title = node.get("title").and_then(Json::as_str).unwrap_or(id).to_owned();
            removed.push((id.to_owned(), title));
        }
        !loose
    });
    if removed.is_empty() {
        return None;
    }
    let steps = removed.iter().map(|(id, title)| format!("\"{title}\" ({id})")).collect::<Vec<_>>().join(", ");
    Some((serde_saphyr::to_string(&document).ok()?, words(language).unconnected.replace("{steps}", &steps)))
}

/// Takes the edges of the step `id` out of the graph (the step itself is already gone): what led into it now leads to
/// what it led to.
pub(super) fn join_around(graph: &mut serde_json::Map<String, Json>, id: &str) {
    let Some(edges) = graph.get_mut("edges").and_then(Json::as_array_mut) else { return };
    let ways_in: Vec<Json> =
        edges.iter().filter(|edge| edge.get("target").and_then(Json::as_str) == Some(id)).cloned().collect();
    let ways_on: Vec<Json> =
        edges.iter().filter(|edge| edge.get("source").and_then(Json::as_str) == Some(id)).cloned().collect();
    edges.retain(|edge| {
        edge.get("target").and_then(Json::as_str) != Some(id) && edge.get("source").and_then(Json::as_str) != Some(id)
    });
    for way_in in &ways_in {
        for way_on in &ways_on {
            let mut joined = way_in.clone();
            if let (Some(object), Some(target)) = (joined.as_object_mut(), way_on.get("target")) {
                object.insert("target".to_owned(), target.clone());
            }
            if !edges.contains(&joined) {
                edges.push(joined);
            }
        }
    }
}

#[cfg(test)]
mod tests;
